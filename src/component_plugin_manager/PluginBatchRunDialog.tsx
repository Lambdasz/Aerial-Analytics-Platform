import React, { useContext, useEffect, useMemo, useRef, useState } from "react";
import {
  Button,
  ButtonGroup,
  Callout,
  Checkbox,
  Dialog,
  HTMLSelect,
  Icon,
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
import type { BatchDependencyIssue, PluginSummary } from "../types/plugin";
import {
  applyFixOrder,
  batchPluginIdsPayload,
  buildBatchScope,
  computeTargetCounts,
  derivePreflightUiState,
  fileNameOf,
  filterImagesByName,
  findLocalOrderViolations,
  isDngImage,
  isStandaloneDng,
  loadSavedPluginOrder,
  mimeTypeOf,
  moveIdByStep,
  reconcilePluginOrder,
  reorderIds,
  resolveExecutableSingleImage,
  resolveOrderedPlugins,
  resolveSelectedPlugins,
  savePluginOrder,
  sortPluginsTopologically,
  summarizeImages,
  togglePluginSelection,
  type BatchScopeMode,
  type ImageCounts,
  type PreflightAsyncResult,
} from "./batchRunUtils";
import { formatErrorMessage, inspectPluginBatch, startPluginBatch } from "./pluginCommands";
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
  const [orderedPluginIds, setOrderedPluginIds] = useState<string[]>(() =>
    reconcilePluginOrder(enabledPlugins, loadSavedPluginOrder()),
  );
  const [selectedPluginIds, setSelectedPluginIds] = useState<string[]>(() =>
    enabledPlugins.map((plugin) => plugin.id),
  );
  const itemRefs = useRef<Map<string, HTMLDivElement>>(new Map());
  const [drag, setDrag] = useState<{
    pluginId: string;
    startY: number;
    offsetY: number;
    targetIndex: number;
    originIndex: number;
  } | null>(null);
  const [preflightResult, setPreflightResult] = useState<PreflightAsyncResult | null>(null);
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

  const updatePluginOrder = (nextOrderedIds: string[]) => {
    setOrderedPluginIds(nextOrderedIds);
    savePluginOrder(nextOrderedIds);
  };

  const reconciledOrderIds = useMemo<string[]>(
    () => reconcilePluginOrder(enabledPlugins, orderedPluginIds),
    [enabledPlugins, orderedPluginIds],
  );

  const orderedPlugins = useMemo<PluginSummary[]>(
    () => resolveOrderedPlugins(enabledPlugins, reconciledOrderIds),
    [enabledPlugins, reconciledOrderIds],
  );

  const defaultOrderIds = useMemo<string[]>(
    () => sortPluginsTopologically(enabledPlugins).map((plugin) => plugin.id),
    [enabledPlugins],
  );

  const isDefaultOrder =
    orderedPlugins.length === defaultOrderIds.length &&
    orderedPlugins.every((plugin, idx) => plugin.id === defaultOrderIds[idx]);

  const activePlugins = useMemo<readonly PluginSummary[]>(
    () => resolveSelectedPlugins(orderedPlugins, selectedPluginIds),
    [orderedPlugins, selectedPluginIds],
  );
  const activePluginIdsKey = useMemo(
    () => activePlugins.map((plugin) => plugin.id).join("\0"),
    [activePlugins],
  );
  const hasConsumers = useMemo(
    () => activePlugins.some((plugin) => (plugin.consumes?.length ?? 0) > 0),
    [activePlugins],
  );
  const localOrderViolations = useMemo(
    () => findLocalOrderViolations(activePlugins),
    [activePlugins],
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
  const scope = useMemo(
    () => buildBatchScope(scopeMode, selectedProjectId, selectedSessionId, selectedImageId),
    [scopeMode, selectedProjectId, selectedSessionId, selectedImageId],
  );

  const inspectKey =
    isOpen && !isLoadingProjects && !isLoadingScopeData && scope !== null && hasConsumers
      ? `${JSON.stringify(scope)}|${activePluginIdsKey}`
      : null;
  const {
    isChecking: isCheckingPreflight,
    report: preflight,
    error: preflightError,
  } = derivePreflightUiState(inspectKey, preflightResult);

  // Inspect backend dependency order and stored upstream artifacts when consumers are active.
  useEffect(() => {
    if (!inspectKey || !scope) return;

    let cancelled = false;
    const currentKey = inspectKey;

    const inspect = async () => {
      try {
        const report = await inspectPluginBatch({
          scope,
          pluginIds: batchPluginIdsPayload(activePlugins),
        });
        if (!cancelled) {
          setPreflightResult({ key: currentKey, report, error: null });
        }
      } catch (err: unknown) {
        if (!cancelled) {
          setPreflightResult({
            key: currentKey,
            report: null,
            error: formatErrorMessage(err),
          });
        }
      }
    };

    void inspect();
    return () => {
      cancelled = true;
    };
  }, [inspectKey, scope, activePlugins]);

  const effectiveIssues = useMemo<BatchDependencyIssue[]>(() => {
    if (preflight && !isCheckingPreflight) {
      return preflight.issues;
    }
    return localOrderViolations.map((v) => ({
      consumerId: v.consumerId,
      consumerName: v.consumerName,
      producerId: v.producerId,
      producerName: v.producerName,
      artifact: v.artifact,
      kind: "wrong_order",
      missingImageCount: targetCounts.analysable,
      totalImageCount: targetCounts.analysable,
    }));
  }, [preflight, isCheckingPreflight, localOrderViolations, targetCounts.analysable]);

  const preflightBlocked =
    hasConsumers &&
    (isCheckingPreflight || preflightError !== null || preflight === null || !preflight.ready);
  const canStartBatch =
    !isLoadingProjects &&
    !isLoadingScopeData &&
    !isSubmitting &&
    scope !== null &&
    activePlugins.length > 0 &&
    targetCounts.analysable > 0 &&
    localOrderViolations.length === 0 &&
    !preflightBlocked;

  const dropIndexAt = (pluginId: string, clientY: number): number =>
    orderedPlugins
      .filter((plugin) => plugin.id !== pluginId)
      .filter((plugin) => {
        const rect = itemRefs.current.get(plugin.id)?.getBoundingClientRect();
        return rect !== undefined && rect.top + rect.height / 2 < clientY;
      }).length;

  const dragHandlePropsFor = (
    pluginId: string,
    index: number,
  ): React.ButtonHTMLAttributes<HTMLButtonElement> | undefined =>
    orderedPlugins.length > 1
      ? {
          onPointerDown: (event) => {
            if (event.button !== 0) return;
            event.preventDefault();
            event.currentTarget.setPointerCapture(event.pointerId);
            setDrag({
              pluginId,
              startY: event.clientY,
              offsetY: 0,
              targetIndex: index,
              originIndex: index,
            });
          },
          onPointerMove: (event) => {
            if (!drag || drag.pluginId !== pluginId) return;
            setDrag({
              ...drag,
              offsetY: event.clientY - drag.startY,
              targetIndex: dropIndexAt(pluginId, event.clientY),
            });
          },
          onPointerUp: (event) => {
            if (!drag || drag.pluginId !== pluginId) return;
            event.currentTarget.releasePointerCapture(event.pointerId);
            if (drag.targetIndex !== drag.originIndex) {
              updatePluginOrder(
                reorderIds(
                  orderedPlugins.map((plugin) => plugin.id),
                  pluginId,
                  drag.targetIndex,
                ),
              );
            }
            setDrag(null);
          },
          onPointerCancel: () => setDrag(null),
          onKeyDown: (event) => {
            const delta = event.key === "ArrowUp" ? -1 : event.key === "ArrowDown" ? 1 : 0;
            if (delta === 0) return;
            event.preventDefault();
            updatePluginOrder(
              moveIdByStep(
                orderedPlugins.map((plugin) => plugin.id),
                pluginId,
                delta,
              ),
            );
          },
        }
      : undefined;

  const handleApplyFix = (addMissingProducers: boolean) => {
    const fixed = applyFixOrder(
      reconciledOrderIds,
      selectedPluginIds,
      enabledPlugins,
      addMissingProducers,
    );
    updatePluginOrder(fixed.orderedIds);
    setSelectedPluginIds(fixed.selectedIds);
  };

  const stepByPluginId = useMemo(() => {
    const map = new Map<string, number>();
    activePlugins.forEach((plugin, idx) => map.set(plugin.id, idx + 1));
    return map;
  }, [activePlugins]);

  const pluginNameById = useMemo(() => {
    const map = new Map<string, string>();
    enabledPlugins.forEach((plugin) => map.set(plugin.id, plugin.name));
    return map;
  }, [enabledPlugins]);

  const hasWrongOrderIssue = effectiveIssues.some((issue) => issue.kind === "wrong_order");
  const hasMissingStoredIssue = effectiveIssues.some(
    (issue) => issue.kind === "missing_upstream_artifact",
  );
  const canAutoFixDependencies =
    (hasWrongOrderIssue || hasMissingStoredIssue) &&
    !effectiveIssues.some((issue) => issue.kind === "producer_unavailable");

  const dropMarker = (
    <div className="batch-drop-marker">
      <div />
    </div>
  );

  const handleStartBatch = async () => {
    if (!scope || activePlugins.length === 0) return;
    setIsSubmitting(true);
    setDialogError(null);
    try {
      const snapshot = await startPluginBatch({
        scope,
        pluginIds: batchPluginIdsPayload(activePlugins),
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

  const visibleError = preflightError ?? dialogError;

  return (
    <Dialog
      isOpen={isOpen}
      onClose={onClose}
      title={dialogTitle}
      style={{ width: 600, maxWidth: "94vw" }}
    >
      <div className="bp6-dialog-body" style={{ maxHeight: "72vh", overflowY: "auto" }}>
        {visibleError && (
          <Callout
            intent={Intent.DANGER}
            title={t("plugins.batch.errorTitle")}
            style={{ marginBottom: 14 }}
          >
            <span style={{ overflowWrap: "anywhere" }}>{visibleError}</span>
          </Callout>
        )}

        {/* Interactive ordered plugin selector (drag-and-drop + selection) */}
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
              {t("plugins.batch.selectPluginsOrdered", {
                selected: activePlugins.length,
                enabled: enabledPlugins.length,
              })}
            </span>
            {enabledPlugins.length > 1 && (
              <div style={{ display: "flex", gap: 6, flexWrap: "wrap" }}>
                <Button
                  small
                  minimal
                  icon="reset"
                  text={t("plugins.batch.defaultOrder")}
                  disabled={isDefaultOrder}
                  onClick={() => updatePluginOrder(defaultOrderIds)}
                />
                <Button
                  small
                  minimal
                  icon="tick-circle"
                  text={t("plugins.batch.selectAll")}
                  disabled={activePlugins.length === enabledPlugins.length}
                  onClick={() => setSelectedPluginIds(orderedPlugins.map((plugin) => plugin.id))}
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
              {orderedPlugins.length > 1 && (
                <div className="bp6-text-muted" style={{ fontSize: 11.5, marginBottom: 6 }}>
                  {t("plugins.batch.dragHint")}
                </div>
              )}
              <div className="batch-plugin-list">
                {orderedPlugins.map((plugin, index) => {
                  const isChosen = selectedPluginIds.includes(plugin.id);
                  const stepNum = stepByPluginId.get(plugin.id);
                  const isDragging = drag?.pluginId === plugin.id;
                  const rowIssues = effectiveIssues.filter(
                    (issue) => issue.consumerId === plugin.id,
                  );
                  const restIndex =
                    drag && index > orderedPlugins.findIndex((p) => p.id === drag.pluginId)
                      ? index - 1
                      : index;
                  const showMarker =
                    drag !== null &&
                    !isDragging &&
                    drag.targetIndex !== drag.originIndex &&
                    restIndex === drag.targetIndex;

                  return (
                    <React.Fragment key={plugin.id}>
                      {showMarker && dropMarker}
                      <div
                        ref={(el) => {
                          if (el) itemRefs.current.set(plugin.id, el);
                          else itemRefs.current.delete(plugin.id);
                        }}
                        className={[
                          "batch-plugin-row",
                          isDragging ? "is-dragging" : "",
                          rowIssues.length > 0 ? "has-warning" : "",
                        ]
                          .filter(Boolean)
                          .join(" ")}
                        style={
                          isDragging ? { transform: `translateY(${drag.offsetY}px)` } : undefined
                        }
                      >
                        {orderedPlugins.length > 1 && (
                          <button
                            type="button"
                            className="batch-plugin-handle"
                            aria-label={t("plugins.batch.dragHandle", { name: plugin.name })}
                            title={t("plugins.batch.dragHandle", { name: plugin.name })}
                            {...dragHandlePropsFor(plugin.id, index)}
                          >
                            <Icon icon="drag-handle-vertical" size={14} />
                          </button>
                        )}
                        <Checkbox
                          checked={isChosen}
                          aria-label={plugin.name}
                          style={{ margin: "3px 0 0" }}
                          onChange={() =>
                            setSelectedPluginIds((prev) => togglePluginSelection(prev, plugin.id))
                          }
                        />
                        <Tag
                          minimal={!isChosen}
                          intent={isChosen ? Intent.PRIMARY : Intent.NONE}
                          style={{ flexShrink: 0, marginTop: 2 }}
                        >
                          {stepNum !== undefined ? `#${stepNum}` : "—"}
                        </Tag>
                        <div className="batch-plugin-main">
                          <div className="batch-plugin-title-line">
                            <span className="batch-plugin-name">{plugin.name}</span>
                            <span className="batch-plugin-version">(v{plugin.version})</span>
                          </div>
                          {isChosen &&
                            (plugin.consumes ?? []).map((rule) => {
                              const issue = rowIssues.find(
                                (item) =>
                                  item.producerId === rule.from_plugin &&
                                  item.artifact === rule.artifact,
                              );
                              if (issue) {
                                const msg =
                                  issue.kind === "wrong_order"
                                    ? t("plugins.batch.depWrongOrder", {
                                        consumer: issue.consumerName,
                                        producer: issue.producerName,
                                        artifact: issue.artifact,
                                      })
                                    : issue.kind === "producer_unavailable"
                                      ? t("plugins.batch.depProducerUnavailable", {
                                          producer: issue.producerName,
                                          artifact: issue.artifact,
                                          missing: issue.missingImageCount,
                                          total: issue.totalImageCount,
                                        })
                                      : t("plugins.batch.depMissingStored", {
                                          producer: issue.producerName,
                                          artifact: issue.artifact,
                                          missing: issue.missingImageCount,
                                          total: issue.totalImageCount,
                                        });
                                return (
                                  <div
                                    key={`${rule.from_plugin}:${rule.artifact}`}
                                    className="batch-plugin-meta is-warn"
                                  >
                                    ↳ {msg}
                                  </div>
                                );
                              }

                              const producerStep = stepByPluginId.get(rule.from_plugin);
                              const producerName =
                                pluginNameById.get(rule.from_plugin) ?? rule.from_plugin;
                              if (
                                producerStep !== undefined &&
                                stepNum !== undefined &&
                                producerStep < stepNum
                              ) {
                                return (
                                  <div
                                    key={`${rule.from_plugin}:${rule.artifact}`}
                                    className="batch-plugin-meta is-ok"
                                  >
                                    ↳{" "}
                                    {t("plugins.batch.chainsFromStep", {
                                      artifact: rule.artifact,
                                      step: producerStep,
                                      producer: producerName,
                                    })}
                                  </div>
                                );
                              }

                              const stored = preflight?.storedReady.find(
                                (s) =>
                                  s.consumerId === plugin.id &&
                                  s.producerId === rule.from_plugin &&
                                  s.artifact === rule.artifact,
                              );
                              if (stored && stored.readyImageCount > 0) {
                                return (
                                  <div
                                    key={`${rule.from_plugin}:${rule.artifact}`}
                                    className="batch-plugin-meta is-ok"
                                  >
                                    ↳{" "}
                                    {t("plugins.batch.chainsFromStored", {
                                      artifact: rule.artifact,
                                      producer: producerName,
                                      ready: stored.readyImageCount,
                                      total: stored.totalImageCount,
                                    })}
                                  </div>
                                );
                              }

                              if (isCheckingPreflight) {
                                return (
                                  <div
                                    key={`${rule.from_plugin}:${rule.artifact}`}
                                    className="batch-plugin-meta is-muted"
                                  >
                                    ↳ {t("plugins.batch.checkingDependencies")}
                                  </div>
                                );
                              }
                              return null;
                            })}
                        </div>
                        {orderedPlugins.length > 1 && (
                          <div className="batch-plugin-actions">
                            <Button
                              small
                              minimal
                              icon="chevron-up"
                              aria-label={t("plugins.batch.moveUp", { name: plugin.name })}
                              title={t("plugins.batch.moveUp", { name: plugin.name })}
                              disabled={index === 0}
                              onClick={() =>
                                updatePluginOrder(
                                  moveIdByStep(
                                    orderedPlugins.map((p) => p.id),
                                    plugin.id,
                                    -1,
                                  ),
                                )
                              }
                            />
                            <Button
                              small
                              minimal
                              icon="chevron-down"
                              aria-label={t("plugins.batch.moveDown", { name: plugin.name })}
                              title={t("plugins.batch.moveDown", { name: plugin.name })}
                              disabled={index === orderedPlugins.length - 1}
                              onClick={() =>
                                updatePluginOrder(
                                  moveIdByStep(
                                    orderedPlugins.map((p) => p.id),
                                    plugin.id,
                                    1,
                                  ),
                                )
                              }
                            />
                          </div>
                        )}
                      </div>
                    </React.Fragment>
                  );
                })}
                {drag !== null &&
                  drag.targetIndex !== drag.originIndex &&
                  drag.targetIndex >= orderedPlugins.length - 1 &&
                  dropMarker}
              </div>
              {activePlugins.length === 0 && (
                <Callout intent={Intent.WARNING} style={{ marginTop: 8 }}>
                  {t("plugins.batch.pickOne")}
                </Callout>
              )}
              {activePlugins.length > 0 && effectiveIssues.length > 0 && (
                <Callout
                  intent={Intent.WARNING}
                  title={t("plugins.batch.depWarningTitle")}
                  style={{ marginTop: 8 }}
                >
                  <div style={{ display: "flex", flexDirection: "column", gap: 6 }}>
                    {effectiveIssues.map((issue) => (
                      <div
                        key={`${issue.consumerId}:${issue.producerId}:${issue.artifact}:${issue.kind}`}
                      >
                        {issue.kind === "wrong_order"
                          ? t("plugins.batch.depWrongOrder", {
                              consumer: issue.consumerName,
                              producer: issue.producerName,
                              artifact: issue.artifact,
                            })
                          : issue.kind === "producer_unavailable"
                            ? t("plugins.batch.depProducerUnavailable", {
                                producer: issue.producerName,
                                artifact: issue.artifact,
                                missing: issue.missingImageCount,
                                total: issue.totalImageCount,
                              })
                            : t("plugins.batch.depMissingStored", {
                                producer: issue.producerName,
                                artifact: issue.artifact,
                                missing: issue.missingImageCount,
                                total: issue.totalImageCount,
                              })}
                      </div>
                    ))}
                    {canAutoFixDependencies && (
                      <div>
                        <Button
                          small
                          intent={Intent.PRIMARY}
                          icon="wrench"
                          text={
                            hasMissingStoredIssue
                              ? t("plugins.batch.enableAndMoveFirst")
                              : t("plugins.batch.fixOrder")
                          }
                          onClick={() => handleApplyFix(hasMissingStoredIssue)}
                        />
                      </div>
                    )}
                  </div>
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
              {activePlugins.length > 1 && (
                <div style={{ marginTop: 6, fontSize: "0.9em", overflowWrap: "anywhere" }}>
                  <strong>{t("plugins.batch.executionOrderLabel")}</strong>{" "}
                  {activePlugins.map((plugin, idx) => `${idx + 1}. ${plugin.name}`).join(" → ")}
                </div>
              )}
              {hasConsumers && (
                <div className="bp6-text-muted" style={{ marginTop: 4, fontSize: "0.88em" }}>
                  {t("plugins.batch.autoChainSummaryNote")}
                </div>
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
