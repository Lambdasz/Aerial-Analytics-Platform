import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  Button,
  Callout,
  Dialog,
  HTMLSelect,
  InputGroup,
  Intent,
  NonIdealState,
  Spinner,
  Tag,
} from "@blueprintjs/core";
import { invoke, isTauri } from "@tauri-apps/api/core";
import { save } from "@tauri-apps/plugin-dialog";

import {
  PluginExecutionModal,
  type PluginExecutionTarget,
} from "../../component_plugin_manager/PluginExecutionModal";
import { formatErrorMessage } from "../../component_plugin_manager/pluginCommands";
import { useI18n } from "../../lib/i18n";
import { useCurrentProject } from "../../shell/currentProject";
import { listProjects, type Project } from "../module-01/projectCommands";
import {
  getImagesBySession,
  getSessionsByProject,
  type Session,
  type StoredImage,
} from "../module-01/sessionCommands";
import type { StandardJobResult } from "../../types/plugin";
import { TreeDataPanel } from "./components/TreeDataPanel";
import { TreeDetectionMap } from "./components/TreeDetectionMap";
import {
  exportTreeDetectionResults,
  getTreeDetectionStatus,
  listTreeDetectionRuns,
  loadTreeDetectionRun,
  saveTreeDetectionReview,
} from "./treeDetectionCommands";
import {
  addManualDraftDetection,
  buildSaveReviewRequest,
  createDraftFromDetail,
  removeDraftDetection,
  restoreDraftDetection,
  updateDraftDetection,
} from "./treeDetectionLogic";
import type {
  DensityUnit,
  EditableTreeDetection,
  ReviewDraftState,
  TreeDetectionHardwareStatus,
  TreeDetectionRunDetail,
  TreeDetectionRunSummary,
  TreeExportFormat,
} from "./types";

import "./Module07Page.css";

const TREE_PLUGIN_ID = "tree-detection-counting";

function inferMime(image: StoredImage): string {
  const fmt = (image.format ?? "").toLowerCase();
  const ext = image.filePath.split(/[/\\]/).pop()?.split(".").pop()?.toLowerCase() ?? "";
  if (fmt === "png" || ext === "png") return "image/png";
  if (fmt === "tiff" || ext === "tif" || ext === "tiff") return "image/tiff";
  return "image/jpeg";
}

export function Module07Page() {
  const { t } = useI18n();
  const { currentProjectId: activeProjectId } = useCurrentProject();

  const [hardware, setHardware] = useState<TreeDetectionHardwareStatus | null>(null);
  const [isLoadingHardware, setIsLoadingHardware] = useState(false);

  const [runs, setRuns] = useState<TreeDetectionRunSummary[]>([]);
  const [isLoadingRuns, setIsLoadingRuns] = useState(false);
  const [selectedRunKey, setSelectedRunKey] = useState<string>("");
  const selectedRunKeyRef = useRef<string>("");

  const [detail, setDetail] = useState<TreeDetectionRunDetail | null>(null);
  const [draft, setDraft] = useState<ReviewDraftState | null>(null);
  const [isLoadingDetail, setIsLoadingDetail] = useState(false);
  const [selectedTreeId, setSelectedTreeId] = useState<string | null>(null);
  const [isAddMode, setIsAddMode] = useState(false);

  const [isSaving, setIsSaving] = useState(false);
  const [isExporting, setIsExporting] = useState(false);
  const [pageError, setPageError] = useState<string | null>(null);
  const [saveBanner, setSaveBanner] = useState<{ intent: Intent; message: string } | null>(null);

  const [isTargetOpen, setIsTargetOpen] = useState(false);
  const [isLoadingTargets, setIsLoadingTargets] = useState(false);
  const [projects, setProjects] = useState<Project[]>([]);
  const [sessions, setSessions] = useState<Session[]>([]);
  const [images, setImages] = useState<StoredImage[]>([]);
  const [selProject, setSelProject] = useState("");
  const [selSession, setSelSession] = useState("");
  const [selImage, setSelImage] = useState("");
  const [imageFilter, setImageFilter] = useState("");
  const [execTarget, setExecTarget] = useState<PluginExecutionTarget | null>(null);

  const inDesktop = isTauri();

  useEffect(() => {
    selectedRunKeyRef.current = selectedRunKey;
  }, [selectedRunKey]);

  const loadHardware = useCallback(async () => {
    if (!inDesktop) return;
    setIsLoadingHardware(true);
    try {
      const status = await getTreeDetectionStatus();
      setHardware(status);
    } catch (err) {
      setPageError(formatErrorMessage(err));
    } finally {
      setIsLoadingHardware(false);
    }
  }, [inDesktop]);

  const openRunDetail = useCallback(
    async (summary: TreeDetectionRunSummary) => {
      if (!summary.pluginOutputPath) {
        setPageError(t("m07.page.missingOutputArtifact"));
        return;
      }
      setIsLoadingDetail(true);
      setPageError(null);
      setSaveBanner(null);
      setIsAddMode(false);
      try {
        const loaded = await loadTreeDetectionRun({
          pluginOutputPath: summary.pluginOutputPath,
          overlayPath: summary.overlayPath,
          treePointsPath: summary.treePointsPath,
          bounds: summary.bounds,
          imageId: summary.imageId,
          sessionId: summary.sessionId,
          executionId: summary.executionId,
          executionTimeMs: summary.totalTimeMs > 0 ? summary.totalTimeMs : null,
        });
        setDetail(loaded);
        setDraft(createDraftFromDetail(loaded));
        setSelectedTreeId(loaded.detections[0]?.detection_id ?? null);
      } catch (err) {
        setPageError(formatErrorMessage(err));
      } finally {
        setIsLoadingDetail(false);
      }
    },
    [t],
  );

  const refreshRuns = useCallback(
    async (preferExecutionId?: string) => {
      if (!inDesktop) return;
      setIsLoadingRuns(true);
      setPageError(null);
      try {
        const list = await listTreeDetectionRuns(activeProjectId ?? null);
        setRuns(list);
        if (list.length === 0) {
          setSelectedRunKey("");
          setDetail(null);
          setDraft(null);
          return;
        }
        const currentKey = selectedRunKeyRef.current;
        const target =
          (preferExecutionId ? list.find((r) => r.executionId === preferExecutionId) : undefined) ??
          list.find((r) => r.executionId === currentKey) ??
          list[0];
        if (target) {
          setSelectedRunKey(target.executionId);
          await openRunDetail(target);
        }
      } catch (err) {
        setPageError(formatErrorMessage(err));
      } finally {
        setIsLoadingRuns(false);
      }
    },
    [activeProjectId, inDesktop, openRunDetail],
  );

  useEffect(() => {
    if (!inDesktop) return;
    let cancelled = false;
    void (async () => {
      await Promise.resolve();
      if (cancelled) return;
      setIsLoadingHardware(true);
      try {
        const status = await getTreeDetectionStatus();
        if (!cancelled) setHardware(status);
      } catch (err) {
        if (!cancelled) setPageError(formatErrorMessage(err));
      } finally {
        if (!cancelled) setIsLoadingHardware(false);
      }
    })();
    return () => {
      cancelled = true;
    };
  }, [inDesktop]);

  useEffect(() => {
    if (!inDesktop) return;
    let cancelled = false;
    void (async () => {
      await Promise.resolve();
      if (cancelled) return;
      setIsLoadingRuns(true);
      setIsLoadingDetail(true);
      try {
        const list = await listTreeDetectionRuns(activeProjectId ?? null);
        if (cancelled) return;
        setRuns(list);
        if (list.length === 0) {
          setSelectedRunKey("");
          setDetail(null);
          setDraft(null);
          return;
        }
        const currentKey = selectedRunKeyRef.current;
        const target = list.find((r) => r.executionId === currentKey) ?? list[0];
        if (target && target.pluginOutputPath) {
          setSelectedRunKey(target.executionId);
          const loaded = await loadTreeDetectionRun({
            pluginOutputPath: target.pluginOutputPath,
            overlayPath: target.overlayPath,
            treePointsPath: target.treePointsPath,
            bounds: target.bounds,
            imageId: target.imageId,
            sessionId: target.sessionId,
            executionId: target.executionId,
            executionTimeMs: target.totalTimeMs > 0 ? target.totalTimeMs : null,
          });
          if (!cancelled) {
            setDetail(loaded);
            setDraft(createDraftFromDetail(loaded));
            setSelectedTreeId(loaded.detections[0]?.detection_id ?? null);
          }
        }
      } catch (err) {
        if (!cancelled) setPageError(formatErrorMessage(err));
      } finally {
        if (!cancelled) {
          setIsLoadingRuns(false);
          setIsLoadingDetail(false);
        }
      }
    })();
    return () => {
      cancelled = true;
    };
  }, [activeProjectId, inDesktop]);

  const handleOpenRunDialog = async () => {
    setIsTargetOpen(true);
    setSelImage("");
    setImageFilter("");
    setIsLoadingTargets(true);
    try {
      const loadedProjects = await listProjects();
      setProjects(loadedProjects);
      const initialProject =
        loadedProjects.find((p) => p.id === activeProjectId)?.id ?? loadedProjects[0]?.id ?? "";
      setSelProject(initialProject);
      if (initialProject) {
        const loadedSessions = await getSessionsByProject(initialProject);
        setSessions(loadedSessions);
        const initialSession = loadedSessions[0]?.id ?? "";
        setSelSession(initialSession);
        if (initialSession) {
          setImages(await getImagesBySession(initialSession));
        } else {
          setImages([]);
        }
      } else {
        setSessions([]);
        setImages([]);
      }
    } catch (err) {
      setPageError(formatErrorMessage(err));
    } finally {
      setIsLoadingTargets(false);
    }
  };

  const handleSelectProject = async (projectId: string) => {
    setSelProject(projectId);
    setSelSession("");
    setSelImage("");
    setIsLoadingTargets(true);
    try {
      const loadedSessions = await getSessionsByProject(projectId);
      setSessions(loadedSessions);
      const first = loadedSessions[0]?.id ?? "";
      setSelSession(first);
      setImages(first ? await getImagesBySession(first) : []);
    } catch (err) {
      setPageError(formatErrorMessage(err));
    } finally {
      setIsLoadingTargets(false);
    }
  };

  const handleSelectSession = async (sessionId: string) => {
    setSelSession(sessionId);
    setSelImage("");
    setIsLoadingTargets(true);
    try {
      setImages(await getImagesBySession(sessionId));
    } catch (err) {
      setPageError(formatErrorMessage(err));
    } finally {
      setIsLoadingTargets(false);
    }
  };

  const handleConfirmTarget = () => {
    const img = images.find((i) => i.id === selImage);
    if (!img) return;
    setIsTargetOpen(false);
    setExecTarget({
      imagePath: img.filePath,
      imageId: img.id,
      mimeType: inferMime(img),
      sessionId: img.sessionId,
    });
  };

  const handleDetectionSuccess = async (result: StandardJobResult) => {
    const target = execTarget;
    setExecTarget(null);
    if (!target) return;

    try {
      await invoke("publish_plugin_run", {
        result,
        layerName: t("m07.page.mapLayerPrefix", {
          name: target.imagePath.split(/[/\\]/).pop() ?? result.job_id,
        }),
        imageId: target.imageId ?? null,
        sessionId: target.sessionId ?? null,
        pluginId: TREE_PLUGIN_ID,
      });
    } catch {
      // Publishing to Map Explorer is best-effort if no map layer artifacts exist.
    }

    const pluginOutputArt = result.artifacts?.plugin_output;
    const overlayArt = result.artifacts?.detection_overlay;
    const pointsArt = result.artifacts?.tree_points;
    if (pluginOutputArt?.file_path) {
      try {
        const loaded = await loadTreeDetectionRun({
          pluginOutputPath: pluginOutputArt.file_path,
          overlayPath: overlayArt?.file_path ?? null,
          treePointsPath: pointsArt?.file_path ?? null,
          bounds:
            overlayArt?.bounds && overlayArt.bounds.length === 4
              ? (overlayArt.bounds as [number, number, number, number])
              : null,
          imageId: target.imageId ?? null,
          sessionId: target.sessionId ?? null,
          executionId: result.job_id,
          executionTimeMs: result.execution_time_ms,
        });
        setDetail(loaded);
        setDraft(createDraftFromDetail(loaded));
        setSelectedTreeId(loaded.detections[0]?.detection_id ?? null);
        setSelectedRunKey(result.job_id);
        setSaveBanner({
          intent: Intent.SUCCESS,
          message: t("m07.page.detectionCompleted", {
            seconds: (result.execution_time_ms / 1000).toFixed(2),
            count: loaded.detections.length,
          }),
        });
      } catch (err) {
        setPageError(formatErrorMessage(err));
      }
    }

    void loadHardware();
    void listTreeDetectionRuns(activeProjectId ?? null)
      .then(setRuns)
      .catch(() => {});
  };

  const handleUpdateTree = useCallback(
    (
      detectionId: string,
      patch: Partial<
        Pick<EditableTreeDetection, "confidence" | "latitude" | "longitude" | "areaM2">
      >,
    ) => {
      setDraft((prev) => (prev ? updateDraftDetection(prev, detectionId, patch) : prev));
      setSaveBanner(null);
    },
    [],
  );

  const handleRemoveTree = useCallback((detectionId: string) => {
    setDraft((prev) => (prev ? removeDraftDetection(prev, detectionId) : prev));
    setSaveBanner(null);
  }, []);

  const handleRestoreTree = useCallback((detectionId: string) => {
    setDraft((prev) => (prev ? restoreDraftDetection(prev, detectionId) : prev));
    setSaveBanner(null);
  }, []);

  const handleAddTreeAt = useCallback((latitude: number, longitude: number) => {
    setDraft((prev) => {
      if (!prev) return prev;
      const { draft: nextDraft, addedId } = addManualDraftDetection(prev, latitude, longitude);
      setSelectedTreeId(addedId);
      return nextDraft;
    });
    setSaveBanner(null);
  }, []);

  const handleChangeDensityUnit = useCallback((unit: DensityUnit) => {
    setDraft((prev) => (prev ? { ...prev, densityUnit: unit } : prev));
  }, []);

  const handleResetDraft = useCallback(() => {
    if (!detail) return;
    setDraft(createDraftFromDetail(detail));
    setSaveBanner({ intent: Intent.NONE, message: t("m07.page.changesDiscarded") });
  }, [detail, t]);

  const handleSaveDraft = async () => {
    if (!detail || !draft) return;
    setIsSaving(true);
    setSaveBanner(null);
    try {
      const request = buildSaveReviewRequest(detail, draft);
      const saved = await saveTreeDetectionReview(request);
      setDetail(saved.detail);
      setDraft(createDraftFromDetail(saved.detail));
      const parts = [
        t("m07.page.savedCorrections", {
          removed: saved.removedCount,
          edited: saved.editedCount,
          added: saved.addedCount,
        }),
      ];
      if (saved.overlayUpdated) parts.push(t("m07.page.overlayRegenerated"));
      if (saved.mapLayerSynced) parts.push(t("m07.page.mapLayerSynced"));
      setSaveBanner({
        intent: Intent.SUCCESS,
        message: parts.join(" "),
      });
      void listTreeDetectionRuns(activeProjectId ?? null)
        .then(setRuns)
        .catch(() => {});
    } catch (err) {
      setSaveBanner({
        intent: Intent.DANGER,
        message: t("m07.page.saveFailed", { error: formatErrorMessage(err) }),
      });
    } finally {
      setIsSaving(false);
    }
  };

  const handleExport = async (format: TreeExportFormat) => {
    if (!detail?.summary.pluginOutputPath) return;
    setIsExporting(true);
    setSaveBanner(null);
    try {
      let destinationPath: string | null = null;
      if (inDesktop) {
        const ext = format === "geojson" ? "geojson" : format;
        const chosen = await save({
          defaultPath: `tree_detection_${detail.metadata.image_id}.${ext}`,
          filters: [{ name: format.toUpperCase(), extensions: [ext] }],
        });
        if (!chosen) {
          setIsExporting(false);
          return;
        }
        destinationPath = chosen;
      }
      const res = await exportTreeDetectionResults({
        pluginOutputPath: detail.summary.pluginOutputPath,
        format,
        destinationPath,
      });
      setSaveBanner({
        intent: Intent.SUCCESS,
        message: t("m07.page.exported", {
          count: res.recordCount,
          format: format.toUpperCase(),
          path: res.filePath ?? t("m07.page.downloadsFallback"),
        }),
      });
    } catch (err) {
      setSaveBanner({
        intent: Intent.DANGER,
        message: t("m07.page.exportFailed", { error: formatErrorMessage(err) }),
      });
    } finally {
      setIsExporting(false);
    }
  };

  const filteredImages = useMemo(() => {
    const q = imageFilter.trim().toLowerCase();
    return q ? images.filter((img) => img.filePath.toLowerCase().includes(q)) : images;
  }, [imageFilter, images]);

  return (
    <div className="m7-page">
      <header className="m7-topbar">
        <div className="m7-topbar-left">
          <h1 className="m7-title">{t("m07.page.title")}</h1>
          <div className="m7-run-selector">
            <HTMLSelect
              value={selectedRunKey}
              disabled={runs.length === 0 || isLoadingRuns}
              onChange={(e) => {
                const execId = e.currentTarget.value;
                setSelectedRunKey(execId);
                const found = runs.find((r) => r.executionId === execId);
                if (found) void openRunDetail(found);
              }}
              options={
                runs.length === 0
                  ? [{ label: t("m07.page.noSavedRuns"), value: "" }]
                  : runs.map((r) => ({
                      label: `${r.imageFilename} · ${t("m07.page.treeCount", { count: r.treeCount })} (${r.executionDevice.toUpperCase()})${
                        r.hasReview ? ` · ${t("m07.page.reviewedTag")}` : ""
                      }`,
                      value: r.executionId,
                    }))
              }
            />
            <Button
              small
              minimal
              icon="refresh"
              loading={isLoadingRuns}
              title={t("m07.page.refreshRuns")}
              onClick={() => void refreshRuns()}
            />
          </div>
        </div>

        <div className="m7-topbar-right">
          {hardware && (
            <div className="m7-hardware-pills">
              <Tag
                minimal
                round
                intent={hardware.cudaAvailable ? Intent.SUCCESS : Intent.WARNING}
                title={
                  hardware.fallbackReason ??
                  t("m07.page.cudaTooltip", {
                    version: hardware.torchVersion ?? "",
                    policy: hardware.gpuPolicySupport,
                  })
                }
              >
                {hardware.cudaAvailable
                  ? `CUDA · ${hardware.deviceName}${hardware.vramMb ? ` (${Math.round(hardware.vramMb / 1024)} GB)` : ""}`
                  : t("m07.page.cpuMode")}
              </Tag>
              <Tag
                minimal
                round
                intent={
                  hardware.modelCacheStatus === "cached"
                    ? Intent.SUCCESS
                    : hardware.modelCacheStatus === "corrupted"
                      ? Intent.DANGER
                      : Intent.PRIMARY
                }
                title={hardware.modelCacheDir ?? undefined}
              >
                {hardware.modelCacheStatus === "cached"
                  ? t("m07.page.modelCached", { size: hardware.modelCacheSizeMb ?? 0 })
                  : hardware.modelCacheStatus === "corrupted"
                    ? t("m07.page.cacheCorrupted")
                    : t("m07.page.modelDownloadsFirstRun")}
              </Tag>
            </div>
          )}
          {isLoadingHardware && <Spinner size={16} />}

          <Button
            intent={Intent.PRIMARY}
            icon="play"
            text={t("m07.page.runDetection")}
            disabled={!inDesktop}
            onClick={() => void handleOpenRunDialog()}
          />
        </div>
      </header>

      {pageError && (
        <Callout intent={Intent.DANGER} className="m7-page-error">
          {pageError}
        </Callout>
      )}

      <div className="m7-workspace">
        {isLoadingDetail ? (
          <div className="m7-loading-state">
            <Spinner size={36} />
            <p>{t("m07.page.loadingResults")}</p>
          </div>
        ) : detail && draft ? (
          <>
            <TreeDataPanel
              detail={detail}
              draft={draft}
              selectedId={selectedTreeId}
              isSaving={isSaving}
              isExporting={isExporting}
              saveBanner={saveBanner}
              onSelectTree={setSelectedTreeId}
              onUpdateTree={handleUpdateTree}
              onRemoveTree={handleRemoveTree}
              onRestoreTree={handleRestoreTree}
              onChangeDensityUnit={handleChangeDensityUnit}
              onChangeReviewerId={(reviewerId) =>
                setDraft((prev) => (prev ? { ...prev, reviewerId } : prev))
              }
              onChangeNote={(note) => setDraft((prev) => (prev ? { ...prev, note } : prev))}
              onResetDraft={handleResetDraft}
              onSaveDraft={() => void handleSaveDraft()}
              onExport={(fmt) => void handleExport(fmt)}
            />
            <TreeDetectionMap
              runKey={detail.summary.executionId}
              detections={draft.items}
              selectedId={selectedTreeId}
              bounds={detail.bounds}
              overlayDataUrl={detail.overlayDataUrl}
              densityUnit={draft.densityUnit}
              isAddMode={isAddMode}
              onToggleAddMode={() => setIsAddMode((v) => !v)}
              onSelectTree={setSelectedTreeId}
              onRemoveTree={handleRemoveTree}
              onAddTreeAt={handleAddTreeAt}
            />
          </>
        ) : (
          <div className="m7-empty-workspace">
            <NonIdealState
              icon="tree"
              title={t("m07.page.emptyTitle")}
              description={inDesktop ? t("m07.page.emptyDesktopDesc") : t("m07.page.emptyWebDesc")}
              action={
                inDesktop ? (
                  <Button
                    intent={Intent.PRIMARY}
                    icon="play"
                    text={t("m07.page.runTreeDetection")}
                    onClick={() => void handleOpenRunDialog()}
                  />
                ) : undefined
              }
            />
          </div>
        )}
      </div>

      <Dialog
        isOpen={isTargetOpen}
        onClose={() => setIsTargetOpen(false)}
        title={t("m07.target.title")}
        style={{ width: 540 }}
      >
        <div className="bp6-dialog-body">
          {isLoadingTargets ? (
            <div style={{ textAlign: "center", padding: "24px 0" }}>
              <Spinner size={28} />
            </div>
          ) : (
            <>
              <div className="bp6-label">{t("m07.target.project")}</div>
              <HTMLSelect
                fill
                value={selProject}
                onChange={(e) => void handleSelectProject(e.currentTarget.value)}
                options={projects.map((p) => ({ label: p.name, value: p.id }))}
              />
              <div className="bp6-label" style={{ marginTop: 12 }}>
                {t("m07.target.session")}
              </div>
              <HTMLSelect
                fill
                value={selSession}
                disabled={sessions.length === 0}
                onChange={(e) => void handleSelectSession(e.currentTarget.value)}
                options={sessions.map((s) => ({
                  label: `${s.name} (${s.dateStart?.slice(0, 10) ?? t("m07.target.noDate")})`,
                  value: s.id,
                }))}
              />
              <div className="bp6-label" style={{ marginTop: 12 }}>
                {t("m07.target.imageLabel", { count: images.length })}
              </div>
              <InputGroup
                small
                fill
                leftIcon="search"
                placeholder={t("m07.target.filterPlaceholder")}
                value={imageFilter}
                onChange={(e) => setImageFilter(e.currentTarget.value)}
              />
              <div className="m7-target-image-list">
                {filteredImages.length === 0 ? (
                  <div className="m7-empty-list">{t("m07.target.noImages")}</div>
                ) : (
                  filteredImages.map((img) => (
                    <button
                      key={img.id}
                      type="button"
                      className={`m7-target-image-row${selImage === img.id ? " m7-target-image-row--active" : ""}`}
                      onClick={() => setSelImage(img.id)}
                    >
                      <span>{img.filePath.split(/[/\\]/).pop()}</span>
                      <span className="m7-mono">
                        {img.width && img.height ? `${img.width}×${img.height}` : ""}
                      </span>
                    </button>
                  ))
                )}
              </div>
            </>
          )}
        </div>
        <div className="bp6-dialog-footer">
          <div className="bp6-dialog-footer-actions">
            <Button text={t("m07.target.cancel")} onClick={() => setIsTargetOpen(false)} />
            <Button
              intent={Intent.PRIMARY}
              icon="play"
              text={t("m07.target.confirm")}
              disabled={!selImage}
              onClick={handleConfirmTarget}
            />
          </div>
        </div>
      </Dialog>

      {execTarget && (
        <PluginExecutionModal
          isOpen
          pluginId={TREE_PLUGIN_ID}
          target={execTarget}
          onClose={() => setExecTarget(null)}
          onSuccess={(result) => void handleDetectionSuccess(result)}
        />
      )}
    </div>
  );
}
