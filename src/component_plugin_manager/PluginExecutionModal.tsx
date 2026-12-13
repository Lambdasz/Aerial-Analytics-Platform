import React, { useEffect, useState, useCallback, useRef } from "react";
import { Dialog, Button, ProgressBar, Callout, Intent, Spinner } from "@blueprintjs/core";
import { listen } from "@tauri-apps/api/event";
import { translate, useI18n } from "../lib/i18n";
import { DynamicParamForm } from "./DynamicParamForm";
import { validateParams } from "./validation";
import {
  getPluginDetails,
  updatePluginConfig,
  startPluginJob,
  abortPluginJob,
  getJobStatus,
  getJobResult,
  formatErrorMessage,
} from "./pluginCommands";
import type { ParameterDefinition, StandardJobResult, JobProgress } from "../types/plugin";
import type { PhotoFrame } from "../modules/module-03/lib/photoFootprint";

export interface PluginExecutionTarget {
  imagePath: string;
  /** Stored image id, so results can be keyed per image downstream. */
  imageId?: string;
  mimeType: string;
  projectId?: string;
  sessionId?: string;
  /** Optional display name of the flight session for structured layer naming. */
  sessionName?: string;
  aoi?: unknown;
  /** Optional georeference / EXIF metadata (e.g., for clipped orthomosaic targets). */
  metadata?: Record<string, unknown>;
  /** Contextual parameters injected after form validation (e.g., `image_bounds`). */
  extraParameters?: Record<string, unknown>;
  /**
   * Frame of a flight photo turned by its camera heading. The plugin works on
   * the photo's unrotated box (its AOI is already moved into that frame), so
   * the run's output is turned back with this frame when it is published.
   */
  photoFrame?: PhotoFrame;
  /** Optional UI context shown above the parameter form (e.g., when launched from an AOI). */
  contextSummary?: {
    aoiName: string;
    imageName: string;
    sourceType: "session_photo" | "orthomosaic";
  };
}

export interface PluginExecutionModalProps {
  isOpen: boolean;
  pluginId: string;
  target: PluginExecutionTarget;
  onClose: () => void;
  onSuccess: (result: StandardJobResult) => void;
}

export const PluginExecutionModal: React.FC<PluginExecutionModalProps> = ({
  isOpen,
  pluginId,
  target,
  onClose,
  onSuccess,
}) => {
  const { t } = useI18n();
  const [paramsDef, setParamsDef] = useState<ParameterDefinition[]>([]);
  const [paramValues, setParamValues] = useState<Record<string, unknown>>({});
  const [errors, setErrors] = useState<Record<string, string>>({});
  const [isLoadingSchema, setIsLoadingSchema] = useState<boolean>(false);
  const [activeJobId, setActiveJobId] = useState<string | null>(null);
  const [isAborting, setIsAborting] = useState<boolean>(false);
  const [isSavingDefault, setIsSavingDefault] = useState<boolean>(false);
  const [saveSuccessNotice, setSaveSuccessNotice] = useState<string | null>(null);
  const [progress, setProgress] = useState<{ percent: number; stage: string } | null>(null);
  const [executionError, setExecutionError] = useState<string | null>(null);

  const activeJobIdRef = useRef<string | null>(null);
  const isMountedRef = useRef<boolean>(true);
  const onSuccessRef = useRef(onSuccess);
  const onCloseRef = useRef(onClose);

  useEffect(() => {
    isMountedRef.current = true;
    return () => {
      isMountedRef.current = false;
    };
  }, []);

  useEffect(() => {
    onSuccessRef.current = onSuccess;
    onCloseRef.current = onClose;
  });

  useEffect(() => {
    activeJobIdRef.current = activeJobId;
  }, [activeJobId]);

  // 1. Fetch plugin parameter definitions when opened
  useEffect(() => {
    if (!isOpen || !pluginId) return;

    let isMounted = true;
    const fetchSchema = async () => {
      setIsLoadingSchema(true);
      setExecutionError(null);
      setSaveSuccessNotice(null);
      setActiveJobId(null);
      setProgress(null);
      setErrors({});

      try {
        const details = await getPluginDetails(pluginId);
        if (!isMounted) return;
        const rawParams = details.parameters;
        let defs: ParameterDefinition[] = [];

        if (rawParams && typeof rawParams === "object") {
          if (Array.isArray((rawParams as { parameters?: ParameterDefinition[] }).parameters)) {
            defs = (rawParams as { parameters: ParameterDefinition[] }).parameters;
          } else if (Array.isArray(rawParams)) {
            defs = rawParams;
          }
        }

        setParamsDef(defs);
        const initial: Record<string, unknown> = {};
        for (const d of defs) {
          let resolved = details.custom_parameters?.[d.name] ?? d.default;
          const isBlank =
            resolved === undefined ||
            resolved === null ||
            (typeof resolved === "string" && resolved.trim() === "");
          if (isBlank && target.extraParameters && d.name in target.extraParameters) {
            const injected = target.extraParameters[d.name];
            resolved =
              d.type === "string" && Array.isArray(injected) ? injected.join(",") : injected;
          }
          initial[d.name] = resolved;
        }
        setParamValues(initial);
      } catch (err) {
        if (!isMounted) return;
        setExecutionError(formatErrorMessage(err));
      } finally {
        if (isMounted) setIsLoadingSchema(false);
      }
    };

    void fetchSchema();

    return () => {
      isMounted = false;
    };
  }, [isOpen, pluginId, target.extraParameters]);

  // 2. Listen for live progress and completion events from Tauri supervisor
  useEffect(() => {
    if (!activeJobId) return;

    let unlistenProgress: (() => void) | undefined;
    let unlistenCompleted: (() => void) | undefined;
    let pollInterval: ReturnType<typeof setInterval> | null = null;
    let isFinished = false;
    let isDisposed = false;

    const finishJob = async (jobId: string, resultPayload?: StandardJobResult) => {
      if (isFinished || isDisposed) return;
      isFinished = true;
      if (pollInterval) clearInterval(pollInterval);

      try {
        let finalResult: StandardJobResult;
        if (resultPayload && resultPayload.job_id === jobId && resultPayload.status !== undefined) {
          finalResult = resultPayload;
        } else {
          finalResult = await getJobResult(jobId);
        }

        if (isDisposed) return;

        if (finalResult.status === "failure") {
          activeJobIdRef.current = null;
          if (isMountedRef.current) {
            setExecutionError(finalResult.error ?? translate("plugins.exec.failed"));
            setProgress(null);
            setActiveJobId(null);
          }
        } else {
          activeJobIdRef.current = null;
          if (isMountedRef.current) {
            setActiveJobId(null);
            setProgress(null);
          }
          onSuccessRef.current(finalResult);
          onCloseRef.current();
        }
      } catch (err) {
        if (isMountedRef.current && !isDisposed) {
          activeJobIdRef.current = null;
          setExecutionError(formatErrorMessage(err));
          setProgress(null);
          setActiveJobId(null);
        }
      }
    };

    const setupListeners = async () => {
      try {
        const up = await listen<JobProgress>("plugin://progress", (event) => {
          if (event.payload.job_id === activeJobIdRef.current && isMountedRef.current) {
            setProgress({ percent: event.payload.percent, stage: event.payload.stage });
          }
        });
        if (isDisposed) {
          up();
          return;
        }
        unlistenProgress = up;

        const uc = await listen<
          StandardJobResult | { job_id: string; status: string; error?: string }
        >("plugin://completed", (event) => {
          if (event.payload.job_id === activeJobIdRef.current) {
            if (event.payload.status === "failure") {
              if (isFinished) return;
              isFinished = true;
              if (pollInterval) clearInterval(pollInterval);
              if (isMountedRef.current) {
                setExecutionError(event.payload.error ?? translate("plugins.exec.failed"));
                setProgress(null);
                setActiveJobId(null);
              }
            } else {
              void finishJob(event.payload.job_id, event.payload as StandardJobResult);
            }
          }
        });
        if (isDisposed) {
          uc();
          return;
        }
        unlistenCompleted = uc;

        // Polling fallback every 1000ms in case completion event is missed or for short jobs
        if (!isDisposed && !isFinished) {
          pollInterval = setInterval(async () => {
            const curId = activeJobIdRef.current;
            if (!curId || isFinished || isDisposed) return;

            try {
              const statusDto = await getJobStatus(curId);
              if (statusDto.state === "Completed") {
                void finishJob(curId);
              } else if (statusDto.state === "Failed") {
                if (isFinished) return;
                isFinished = true;
                if (pollInterval) clearInterval(pollInterval);
                if (isMountedRef.current && !isDisposed) {
                  const errMsg =
                    statusDto.data && typeof statusDto.data.error === "string"
                      ? statusDto.data.error
                      : translate("plugins.exec.failed");
                  setExecutionError(errMsg);
                  setProgress(null);
                  setActiveJobId(null);
                }
              } else if (statusDto.state === "Aborted") {
                if (isFinished) return;
                isFinished = true;
                if (pollInterval) clearInterval(pollInterval);
                if (isMountedRef.current && !isDisposed) {
                  setExecutionError(translate("plugins.exec.aborted"));
                  setProgress(null);
                  setActiveJobId(null);
                }
              }
            } catch {
              // Ignore polling errors
            }
          }, 1000);
        }
      } catch (err) {
        if (isMountedRef.current && !isDisposed) {
          setExecutionError(formatErrorMessage(err));
        }
      }
    };

    void setupListeners();

    return () => {
      isDisposed = true;
      if (unlistenProgress) unlistenProgress();
      if (unlistenCompleted) unlistenCompleted();
      if (pollInterval) clearInterval(pollInterval);
      const targetId = activeJobIdRef.current ?? activeJobId;
      if (targetId && !isFinished) {
        void abortPluginJob(targetId).catch(() => {});
      }
    };
  }, [activeJobId]);

  // 3. Handle Job Submission
  const handleLaunch = useCallback(async () => {
    const validation = validateParams(paramsDef, paramValues);
    if (!validation.isValid) {
      setErrors(validation.errors);
      return;
    }
    setErrors({});
    setExecutionError(null);

    try {
      const mergedParameters: Record<string, unknown> = {
        ...(target.extraParameters ?? {}),
        ...validation.data,
      };
      // If a schema field (e.g. Module 8 `image_bounds`) was left empty in the form,
      // keep the contextual value from `extraParameters` instead of overwriting it with "".
      if (target.extraParameters) {
        for (const [key, extraVal] of Object.entries(target.extraParameters)) {
          const formVal = validation.data[key];
          if (
            formVal === undefined ||
            formVal === null ||
            (typeof formVal === "string" && formVal.trim() === "")
          ) {
            mergedParameters[key] = extraVal;
          }
        }
      }

      const handle = await startPluginJob({
        plugin_id: pluginId,
        session_id: target.sessionId,
        target_image_path: target.imagePath,
        mime_type: target.mimeType,
        aoi: target.aoi,
        parameters: mergedParameters,
        metadata: target.metadata,
      });

      activeJobIdRef.current = handle.job_id;
      setActiveJobId(handle.job_id);
      // Wait for job completion via event listener or polling fallback
    } catch (err) {
      activeJobIdRef.current = null;
      setExecutionError(formatErrorMessage(err));
      setActiveJobId(null);
    }
  }, [paramsDef, paramValues, pluginId, target]);

  // 3b. Handle Save as Default
  const handleSaveAsDefault = useCallback(async () => {
    const validation = validateParams(paramsDef, paramValues);
    if (!validation.isValid) {
      setErrors(validation.errors);
      return;
    }
    setErrors({});
    setIsSavingDefault(true);
    setSaveSuccessNotice(null);
    setExecutionError(null);

    try {
      await updatePluginConfig(pluginId, validation.data);
      setSaveSuccessNotice(translate("plugins.config.saved"));
      setTimeout(() => {
        setSaveSuccessNotice(null);
      }, 4000);
    } catch (err) {
      setExecutionError(formatErrorMessage(err));
    } finally {
      setIsSavingDefault(false);
    }
  }, [paramsDef, paramValues, pluginId]);

  // 4. Handle Abort Job
  const handleAbort = useCallback(async () => {
    if (!activeJobId) return;
    setIsAborting(true);
    try {
      await abortPluginJob(activeJobId);
      activeJobIdRef.current = null;
      if (isMountedRef.current) {
        setActiveJobId(null);
        setProgress(null);
        setExecutionError(translate("plugins.exec.cancelled"));
      }
    } catch (err) {
      if (isMountedRef.current) {
        setExecutionError(formatErrorMessage(err));
      }
    } finally {
      if (isMountedRef.current) {
        setIsAborting(false);
      }
    }
  }, [activeJobId]);

  const handleClose = () => {
    const idToAbort = activeJobIdRef.current ?? activeJobId;
    if (idToAbort) {
      activeJobIdRef.current = null;
      void abortPluginJob(idToAbort).catch(() => {});
    }
    onClose();
  };

  return (
    <Dialog
      isOpen={isOpen}
      onClose={handleClose}
      title={t("plugins.exec.title", { id: pluginId })}
      canEscapeKeyClose={!activeJobId}
      canOutsideClickClose={!activeJobId}
      className="plugin-manager-dialog"
      style={{ width: 560, maxWidth: "95vw" }}
    >
      <div className="bp6-dialog-body" style={{ minHeight: 180 }}>
        {target.contextSummary && (
          <Callout
            intent={Intent.PRIMARY}
            icon="polygon-filter"
            style={{ marginBottom: 14, borderRadius: 8, fontSize: 12 }}
          >
            <div>
              <strong>{t("plugins.exec.aoi")}</strong> {target.contextSummary.aoiName}
            </div>
            <div style={{ marginTop: 2, opacity: 0.9 }}>
              <strong>
                {target.contextSummary.sourceType === "orthomosaic"
                  ? t("plugins.exec.orthomosaic")
                  : t("plugins.exec.sessionPhoto")}
              </strong>{" "}
              {target.contextSummary.imageName}
            </div>
          </Callout>
        )}

        {saveSuccessNotice && (
          <Callout intent={Intent.SUCCESS} style={{ marginBottom: 16 }}>
            {saveSuccessNotice}
          </Callout>
        )}

        {executionError && (
          <Callout
            intent={Intent.DANGER}
            title={t("plugins.exec.notice")}
            style={{ marginBottom: 16 }}
          >
            {executionError}
          </Callout>
        )}

        {isLoadingSchema ? (
          <div style={{ textAlign: "center", padding: "32px 0" }}>
            <Spinner size={32} />
            <p className="bp6-text-muted" style={{ marginTop: 8 }}>
              {t("plugins.exec.loadingParams")}
            </p>
          </div>
        ) : !activeJobId ? (
          <DynamicParamForm
            parameters={paramsDef}
            values={paramValues}
            errors={errors}
            onChange={(k, v) => setParamValues((prev) => ({ ...prev, [k]: v }))}
          />
        ) : (
          <div style={{ padding: "16px 0" }}>
            <p style={{ overflowWrap: "anywhere" }}>
              <strong>{t("plugins.exec.stage")}</strong>{" "}
              {progress?.stage ?? t("plugins.exec.initializing")}
            </p>
            <ProgressBar
              value={progress ? progress.percent / 100 : undefined}
              intent={Intent.PRIMARY}
            />
            {progress && (
              <p
                className="bp6-text-muted"
                style={{ textAlign: "right", marginTop: 4, fontSize: "0.85em" }}
              >
                {t("plugins.exec.percent", { percent: progress.percent })}
              </p>
            )}
          </div>
        )}
      </div>

      <div className="bp6-dialog-footer">
        <div className="bp6-dialog-footer-actions">
          {activeJobId ? (
            <Button
              intent={Intent.DANGER}
              text={t("plugins.exec.abort")}
              onClick={() => {
                void handleAbort();
              }}
              loading={isAborting}
            />
          ) : (
            <div
              style={{
                display: "flex",
                justifyContent: "space-between",
                flexWrap: "wrap",
                gap: 8,
                width: "100%",
                alignItems: "center",
              }}
            >
              <div>
                {paramsDef.length > 0 && (
                  <Button
                    icon="floppy-disk"
                    text={t("plugins.config.saveDefault")}
                    onClick={() => {
                      void handleSaveAsDefault();
                    }}
                    loading={isSavingDefault}
                    disabled={isLoadingSchema}
                  />
                )}
              </div>
              <div style={{ display: "flex", gap: 8 }}>
                <Button onClick={onClose} text={t("common.cancel")} disabled={isSavingDefault} />
                <Button
                  intent={Intent.PRIMARY}
                  text={t("plugins.exec.execute")}
                  onClick={() => {
                    void handleLaunch();
                  }}
                  disabled={isLoadingSchema || isSavingDefault}
                />
              </div>
            </div>
          )}
        </div>
      </div>
    </Dialog>
  );
};
