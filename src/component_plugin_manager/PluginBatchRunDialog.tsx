import { useContext, useEffect, useMemo, useState } from "react";
import {
  Button,
  ButtonGroup,
  Callout,
  Dialog,
  HTMLSelect,
  InputGroup,
  Intent,
  Spinner,
  Tag,
} from "@blueprintjs/core";

import type { TaskSnapshot } from "../lib/backgroundTasks";
import { useI18n } from "../lib/i18n";
import { Rich } from "../lib/i18n/Rich";
import { listProjects, type Project } from "../modules/module-01/projectCommands";
import {
  commandErrorMessage,
  getImagesBySession,
  getSessionsByProject,
  type Session,
  type StoredImage,
} from "../modules/module-01/sessionCommands";
import { isTurned, makePhotoFrame } from "../modules/module-03/lib/photoFootprint";
import { CurrentProjectContext } from "../shell/currentProject";
import type { PluginSummary } from "../types/plugin";
import {
  batchPluginIdsPayload,
  buildBatchScope,
  computeTargetCounts,
  fileNameOf,
  filterImagesByName,
  isDngImage,
  isStandaloneDng,
  mimeTypeOf,
  resolveExecutableSingleImage,
  resolveSelectedPlugins,
  summarizeImages,
  togglePluginSelection,
  type BatchScopeMode,
  type ImageCounts,
} from "./batchRunUtils";
import { formatErrorMessage, startPluginBatch } from "./pluginCommands";
import type { PluginExecutionTarget } from "./PluginExecutionModal";

export interface PluginBatchRunDialogProps {
  isOpen: boolean;
  /** All currently enabled plugins from Plugin Manager. */
  enabledPlugins: PluginSummary[];
  onClose: () => void;
  onBatchStarted: (snapshot: TaskSnapshot) => void;
  onOpenSinglePluginModal: (pluginId: string, target: PluginExecutionTarget) => void;
}

interface ProjectScopeData {
  projectId: string;
  sessions: Session[];
  imagesBySession: Record<string, StoredImage[]>;
}

export function PluginBatchRunDialog({
  isOpen,
  enabledPlugins,
  onClose,
  onBatchStarted,
  onOpenSinglePluginModal,
}: PluginBatchRunDialogProps) {
  const { t } = useI18n();
  const activeAppProjectId = useContext(CurrentProjectContext)?.currentProjectId ?? null;
  const [scopeMode, setScopeMode] = useState<BatchScopeMode>("project");
  const [selectedPluginIds, setSelectedPluginIds] = useState<string[]>(() =>
    enabledPlugins.map((plugin) => plugin.id),
  );
  const [projects, setProjects] = useState<Project[]>([]);
  const [projectsLoaded, setProjectsLoaded] = useState<boolean>(false);
  const [scopeData, setScopeData] = useState<ProjectScopeData | null>(null);
  const [selectedProjectId, setSelectedProjectId] = useState<string>(
    () => activeAppProjectId ?? "",
  );
  const [selectedSessionId, setSelectedSessionId] = useState<string>("");
  const [selectedImageId, setSelectedImageId] = useState<string>("");
  const [imageFilter, setImageFilter] = useState<string>("");
  const [isSubmitting, setIsSubmitting] = useState<boolean>(false);
  const [dialogError, setDialogError] = useState<string | null>(null);

  // Load projects on mount while open
  useEffect(() => {
    if (!isOpen) return;
    let cancelled = false;

    const load = async () => {
      try {
        const loaded = await listProjects();
        if (cancelled) return;
        setProjects(loaded);
        setSelectedProjectId((prev) => {
          if (prev && loaded.some((p) => p.id === prev)) return prev;
          if (activeAppProjectId && loaded.some((p) => p.id === activeAppProjectId)) {
            return activeAppProjectId;
          }
          return loaded[0]?.id ?? "";
        });
      } catch (err: unknown) {
        if (!cancelled) setDialogError(commandErrorMessage(err));
      } finally {
        if (!cancelled) setProjectsLoaded(true);
      }
    };

    void load();
    return () => {
      cancelled = true;
    };
  }, [isOpen, activeAppProjectId]);

  // Load sessions & images whenever selectedProjectId changes
  useEffect(() => {
    if (!isOpen || !selectedProjectId) return;
    let cancelled = false;
    const projectIdToLoad = selectedProjectId;

    const load = async () => {
      try {
        const loadedSessions = await getSessionsByProject(projectIdToLoad);
        if (cancelled) return;
        const entries = await Promise.all(
          loadedSessions.map(async (session) => {
            const imgs = await getImagesBySession(session.id);
            return [session.id, imgs] as const;
          }),
        );
        if (cancelled) return;
        setScopeData({
          projectId: projectIdToLoad,
          sessions: loadedSessions,
          imagesBySession: Object.fromEntries(entries),
        });
        setSelectedSessionId((prev) =>
          prev && loadedSessions.some((s) => s.id === prev) ? prev : (loadedSessions[0]?.id ?? ""),
        );
        setSelectedImageId("");
      } catch (err: unknown) {
        if (!cancelled) {
          setDialogError(commandErrorMessage(err));
          setScopeData({
            projectId: projectIdToLoad,
            sessions: [],
            imagesBySession: {},
          });
        }
      }
    };

    void load();
    return () => {
      cancelled = true;
    };
  }, [isOpen, selectedProjectId]);

  const isLoadingProjects = isOpen && !projectsLoaded;
  const isLoadingScopeData =
    isOpen && Boolean(selectedProjectId) && scopeData?.projectId !== selectedProjectId;

  const sessions = useMemo<Session[]>(
    () => (scopeData?.projectId === selectedProjectId ? scopeData.sessions : []),
    [scopeData, selectedProjectId],
  );

  const imagesBySession = useMemo<Record<string, StoredImage[]>>(
    () => (scopeData?.projectId === selectedProjectId ? scopeData.imagesBySession : {}),
    [scopeData, selectedProjectId],
  );

  const activePlugins = useMemo<readonly PluginSummary[]>(
    () => resolveSelectedPlugins(enabledPlugins, selectedPluginIds),
    [enabledPlugins, selectedPluginIds],
  );
  const singleSelectedPlugin = activePlugins.length === 1 ? activePlugins[0] : null;

  const allProjectImages = useMemo<StoredImage[]>(
    () => sessions.flatMap((session) => imagesBySession[session.id] ?? []),
    [sessions, imagesBySession],
  );

  const sessionImages = useMemo<StoredImage[]>(
    () => (selectedSessionId ? (imagesBySession[selectedSessionId] ?? []) : []),
    [imagesBySession, selectedSessionId],
  );

  const projectCounts = useMemo(() => summarizeImages(allProjectImages), [allProjectImages]);
  const sessionCounts = useMemo(() => summarizeImages(sessionImages), [sessionImages]);

  const filteredSessionImages = useMemo(
    () => filterImagesByName(sessionImages, imageFilter),
    [sessionImages, imageFilter],
  );

  const selectedImage = useMemo(
    () => sessionImages.find((image) => image.id === selectedImageId) ?? null,
    [sessionImages, selectedImageId],
  );

  const resolvedSingleImage = useMemo(
    () => (selectedImage ? resolveExecutableSingleImage(selectedImage, sessionImages) : null),
    [selectedImage, sessionImages],
  );

  const targetCounts = useMemo<ImageCounts>(
    () =>
      computeTargetCounts(
        scopeMode,
        projectCounts,
        sessionCounts,
        selectedImage,
        resolvedSingleImage,
      ),
    [scopeMode, projectCounts, sessionCounts, selectedImage, resolvedSingleImage],
  );

  const estimatedRuns = targetCounts.analysable * activePlugins.length;
  const scope = buildBatchScope(scopeMode, selectedProjectId, selectedSessionId, selectedImageId);
  const canStartBatch =
    !isLoadingProjects &&
    !isLoadingScopeData &&
    !isSubmitting &&
    scope !== null &&
    activePlugins.length > 0 &&
    targetCounts.analysable > 0;

  const handleStartBatch = async () => {
    if (!scope || activePlugins.length === 0) return;
    setIsSubmitting(true);
    setDialogError(null);
    try {
      const snapshot = await startPluginBatch({
        scope,
        pluginIds: batchPluginIdsPayload(enabledPlugins, activePlugins),
      });
      onBatchStarted(snapshot);
      onClose();
    } catch (err) {
      setDialogError(formatErrorMessage(err));
    } finally {
      setIsSubmitting(false);
    }
  };

  const handleOpenCustomParams = () => {
    if (!singleSelectedPlugin || !resolvedSingleImage) return;
    const session = sessions.find((s) => s.id === resolvedSingleImage.sessionId);
    const frame = makePhotoFrame(
      resolvedSingleImage.locationLon,
      resolvedSingleImage.locationLat,
      resolvedSingleImage.headingDeg,
    );
    onOpenSinglePluginModal(singleSelectedPlugin.id, {
      imagePath: resolvedSingleImage.filePath,
      imageId: resolvedSingleImage.id,
      mimeType: mimeTypeOf(resolvedSingleImage),
      projectId: selectedProjectId || undefined,
      sessionId: resolvedSingleImage.sessionId,
      sessionName: session?.name,
      photoFrame: isTurned(frame) ? frame : undefined,
    });
    onClose();
  };

  const dialogTitle = singleSelectedPlugin
    ? t("plugins.batch.titleSingle", { name: singleSelectedPlugin.name })
    : activePlugins.length > 1
      ? t("plugins.batch.titleMulti", { count: activePlugins.length })
      : t("plugins.batch.titleEmpty");

  return (
    <Dialog
      isOpen={isOpen}
      onClose={onClose}
      title={dialogTitle}
      style={{ width: 600, maxWidth: "94vw" }}
    >
      <div className="bp6-dialog-body" style={{ maxHeight: "72vh", overflowY: "auto" }}>
        {dialogError && (
          <Callout
            intent={Intent.DANGER}
            title={t("plugins.batch.errorTitle")}
            style={{ marginBottom: 14 }}
          >
            <span style={{ overflowWrap: "anywhere" }}>{dialogError}</span>
          </Callout>
        )}

        {/* Interactive plugin selector (1, subset, or all enabled plugins) */}
        <div style={{ marginBottom: 14 }}>
          <div
            style={{
              display: "flex",
              alignItems: "center",
              justifyContent: "space-between",
              gap: 8,
              flexWrap: "wrap",
              marginBottom: 6,
            }}
          >
            <span className="bp6-label" style={{ margin: 0 }}>
              {t("plugins.batch.selectPlugins", {
                selected: activePlugins.length,
                enabled: enabledPlugins.length,
              })}
            </span>
            {enabledPlugins.length > 1 && (
              <div style={{ display: "flex", gap: 6, flexWrap: "wrap" }}>
                <Button
                  small
                  minimal
                  icon="tick-circle"
                  text={t("plugins.batch.selectAll")}
                  disabled={activePlugins.length === enabledPlugins.length}
                  onClick={() => setSelectedPluginIds(enabledPlugins.map((plugin) => plugin.id))}
                />
                <Button
                  small
                  minimal
                  icon="cross"
                  text={t("plugins.batch.clearSelection")}
                  disabled={activePlugins.length === 0}
                  onClick={() => setSelectedPluginIds([])}
                />
              </div>
            )}
          </div>
          {enabledPlugins.length === 0 ? (
            <Callout intent={Intent.WARNING} style={{ marginTop: 6 }}>
              {t("plugins.batch.noEnabled")}
            </Callout>
          ) : (
            <>
              <div style={{ display: "flex", flexWrap: "wrap", gap: 6 }}>
                {enabledPlugins.map((plugin) => {
                  const isChosen = selectedPluginIds.includes(plugin.id);
                  return (
                    <Tag
                      key={plugin.id}
                      interactive
                      icon={isChosen ? "tick" : "plus"}
                      intent={isChosen ? Intent.PRIMARY : Intent.NONE}
                      minimal={!isChosen}
                      multiline
                      onClick={() =>
                        setSelectedPluginIds((prev) => togglePluginSelection(prev, plugin.id))
                      }
                    >
                      {plugin.name} (v{plugin.version})
                    </Tag>
                  );
                })}
              </div>
              {activePlugins.length === 0 && (
                <Callout intent={Intent.WARNING} style={{ marginTop: 8 }}>
                  {t("plugins.batch.pickOne")}
                </Callout>
              )}
            </>
          )}
        </div>

        {/* Scope selector */}
        <div style={{ marginBottom: 14 }}>
          <div className="bp6-label" style={{ marginBottom: 6 }}>
            {t("plugins.batch.scopeLabel")}
          </div>
          <ButtonGroup fill style={{ flexWrap: "wrap" }}>
            <Button
              icon="projects"
              active={scopeMode === "project"}
              intent={scopeMode === "project" ? Intent.PRIMARY : Intent.NONE}
              text={t("plugins.batch.scopeProject")}
              onClick={() => setScopeMode("project")}
            />
            <Button
              icon="folder-close"
              active={scopeMode === "session"}
              intent={scopeMode === "session" ? Intent.PRIMARY : Intent.NONE}
              text={t("plugins.batch.scopeSession")}
              onClick={() => setScopeMode("session")}
            />
            <Button
              icon="media"
              active={scopeMode === "image"}
              intent={scopeMode === "image" ? Intent.PRIMARY : Intent.NONE}
              text={t("plugins.batch.scopeImage")}
              onClick={() => setScopeMode("image")}
            />
          </ButtonGroup>
        </div>

        {isLoadingProjects ? (
          <div style={{ textAlign: "center", padding: "24px 0" }}>
            <Spinner size={28} />
          </div>
        ) : projects.length === 0 ? (
          <Callout intent={Intent.WARNING}>{t("plugins.batch.noProjects")}</Callout>
        ) : (
          <>
            <div className="bp6-label">{t("plugins.target.project")}</div>
            <HTMLSelect
              fill
              value={selectedProjectId}
              onChange={(e) => {
                setDialogError(null);
                setSelectedProjectId(e.currentTarget.value);
                setSelectedSessionId("");
                setSelectedImageId("");
                setImageFilter("");
              }}
              options={projects.map((project) => ({
                label: project.name,
                value: project.id,
              }))}
            />

            {(scopeMode === "session" || scopeMode === "image") && (
              <>
                <div className="bp6-label" style={{ marginTop: 12 }}>
                  {t("plugins.target.session")}
                </div>
                <HTMLSelect
                  fill
                  value={selectedSessionId}
                  disabled={sessions.length === 0 || isLoadingScopeData}
                  onChange={(e) => {
                    setSelectedSessionId(e.currentTarget.value);
                    setSelectedImageId("");
                    setImageFilter("");
                  }}
                  options={
                    sessions.length === 0
                      ? [{ label: t("plugins.batch.noSessions"), value: "" }]
                      : sessions.map((session) => {
                          const counts = summarizeImages(imagesBySession[session.id] ?? []);
                          return {
                            label: t("plugins.batch.sessionOption", {
                              name: session.name,
                              date: session.dateStart?.slice(0, 10) || t("plugins.target.noDate"),
                              count: counts.analysable,
                            }),
                            value: session.id,
                          };
                        })
                  }
                />
              </>
            )}

            {scopeMode === "image" && (
              <>
                <div className="bp6-label" style={{ marginTop: 12 }}>
                  {t("plugins.batch.imageHeading", {
                    ready: sessionCounts.analysable,
                    total: sessionImages.length,
                  })}
                </div>
                <InputGroup
                  small
                  fill
                  leftIcon="search"
                  placeholder={t("plugins.batch.imageSearchPlaceholder")}
                  value={imageFilter}
                  onChange={(e) => setImageFilter(e.target.value)}
                />
                <div
                  style={{
                    maxHeight: 200,
                    overflowY: "auto",
                    border: "1px solid var(--color-hairline-silver, #d6d6d6)",
                    borderRadius: 4,
                    marginTop: 6,
                  }}
                >
                  {isLoadingScopeData ? (
                    <div style={{ textAlign: "center", padding: 16 }}>
                      <Spinner size={20} />
                    </div>
                  ) : filteredSessionImages.length === 0 ? (
                    <div className="bp6-text-muted" style={{ padding: 12, fontSize: "0.85em" }}>
                      {sessionImages.length === 0
                        ? t("plugins.target.noImages")
                        : t("plugins.target.noImageMatch")}
                    </div>
                  ) : (
                    filteredSessionImages.map((image) => {
                      const isStandalone = isStandaloneDng(image);
                      const isSelected = selectedImageId === image.id;
                      return (
                        <div
                          key={image.id}
                          role="button"
                          tabIndex={0}
                          onClick={() => setSelectedImageId(image.id)}
                          onKeyDown={(e) => {
                            if (e.key === "Enter" || e.key === " ") {
                              e.preventDefault();
                              setSelectedImageId(image.id);
                            }
                          }}
                          style={{
                            display: "flex",
                            justifyContent: "space-between",
                            alignItems: "center",
                            gap: 8,
                            padding: "6px 10px",
                            fontSize: "0.84em",
                            cursor: "pointer",
                            background: isSelected ? "rgba(19, 124, 189, 0.12)" : "transparent",
                          }}
                        >
                          <span
                            style={{
                              overflow: "hidden",
                              textOverflow: "ellipsis",
                              whiteSpace: "nowrap",
                              minWidth: 0,
                            }}
                          >
                            {fileNameOf(image.filePath)}
                          </span>
                          <span className="bp6-text-muted" style={{ flexShrink: 0 }}>
                            {isStandalone
                              ? t("plugins.batch.statusStandaloneDng")
                              : isDngImage(image)
                                ? t("plugins.batch.statusPairedDng")
                                : t("plugins.batch.statusReady")}
                          </span>
                        </div>
                      );
                    })
                  )}
                </div>
              </>
            )}

            {/* Summary callout */}
            <Callout
              intent={targetCounts.analysable > 0 ? Intent.PRIMARY : Intent.WARNING}
              style={{ marginTop: 14 }}
            >
              {isLoadingScopeData ? (
                <span>{t("plugins.batch.calculating")}</span>
              ) : scopeMode === "project" ? (
                <div>
                  <Rich
                    text={t("plugins.batch.summaryProject", {
                      sessions: sessions.length,
                      images: projectCounts.analysable,
                      plugins: activePlugins.length,
                    })}
                    values={{
                      label: <strong>{t("plugins.batch.summaryProjectLabel")}</strong>,
                      runs: (
                        <strong>{t("plugins.batch.runsCount", { count: estimatedRuns })}</strong>
                      ),
                    }}
                  />
                  {projectCounts.skippedDngs > 0 && (
                    <div className="bp6-text-muted" style={{ marginTop: 4, fontSize: "0.9em" }}>
                      {t("plugins.batch.skippedDngNote", { count: projectCounts.skippedDngs })}
                    </div>
                  )}
                </div>
              ) : scopeMode === "session" ? (
                <div>
                  <Rich
                    text={t("plugins.batch.summarySession", {
                      images: sessionCounts.analysable,
                      plugins: activePlugins.length,
                    })}
                    values={{
                      label: <strong>{t("plugins.batch.summarySessionLabel")}</strong>,
                      runs: (
                        <strong>{t("plugins.batch.runsCount", { count: estimatedRuns })}</strong>
                      ),
                    }}
                  />
                  {sessionCounts.skippedDngs > 0 && (
                    <div className="bp6-text-muted" style={{ marginTop: 4, fontSize: "0.9em" }}>
                      {t("plugins.batch.skippedDngNote", { count: sessionCounts.skippedDngs })}
                    </div>
                  )}
                </div>
              ) : selectedImage ? (
                resolvedSingleImage ? (
                  <div>
                    <Rich
                      text={t("plugins.batch.summaryImage", {
                        name: fileNameOf(resolvedSingleImage.filePath),
                        plugins: activePlugins.length,
                      })}
                      values={{
                        label: <strong>{t("plugins.batch.summaryImageLabel")}</strong>,
                        runs: (
                          <strong>{t("plugins.batch.runsCount", { count: estimatedRuns })}</strong>
                        ),
                      }}
                    />
                  </div>
                ) : (
                  <div>{t("plugins.batch.standaloneDngBlocked")}</div>
                )
              ) : (
                <div>{t("plugins.batch.chooseImagePrompt")}</div>
              )}
            </Callout>
          </>
        )}
      </div>

      <div className="bp6-dialog-footer">
        <div
          className="bp6-dialog-footer-actions"
          style={{
            display: "flex",
            justifyContent: "space-between",
            alignItems: "center",
            flexWrap: "wrap",
            gap: 8,
            width: "100%",
          }}
        >
          <div>
            {singleSelectedPlugin && scopeMode === "image" && (
              <Button
                icon="settings"
                text={t("plugins.batch.customParams")}
                disabled={!resolvedSingleImage || isSubmitting}
                onClick={handleOpenCustomParams}
              />
            )}
          </div>
          <div style={{ display: "flex", gap: 8, flexWrap: "wrap" }}>
            <Button text={t("common.cancel")} onClick={onClose} disabled={isSubmitting} />
            <Button
              intent={Intent.SUCCESS}
              icon="play"
              text={
                estimatedRuns > 0
                  ? t("plugins.batch.runActionCount", { count: estimatedRuns })
                  : t("plugins.batch.runAction")
              }
              loading={isSubmitting}
              disabled={!canStartBatch}
              onClick={() => void handleStartBatch()}
            />
          </div>
        </div>
      </div>
    </Dialog>
  );
}
