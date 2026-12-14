import { useEffect, useState } from "react";
import {
  Alert,
  Button,
  Callout,
  Dialog,
  DialogBody,
  DialogFooter,
  Divider,
  Intent,
  Radio,
  RadioGroup,
  Spinner,
} from "@blueprintjs/core";

import { useI18n } from "../lib/i18n";
import { formatBytes } from "../lib/i18n/format";
import type {
  JobRetentionPolicy,
  RetentionSettingsDto,
  RunCleanupPreviewDto,
  RunCleanupReportDto,
} from "../types/plugin";
import {
  cleanupUnreferencedPluginRuns,
  formatErrorMessage,
  getJobRetentionPolicy,
  previewUnreferencedPluginRuns,
  setJobRetentionPolicy,
} from "./pluginCommands";

const ENV_VAR_NAME = "AAP_JOB_RETENTION_DAYS";

export interface PluginRunRetentionDialogProps {
  settings: RetentionSettingsDto | null;
  onSettingsChanged: (settings: RetentionSettingsDto) => void;
  onClose: () => void;
}

export function PluginRunRetentionDialog({
  settings,
  onSettingsChanged,
  onClose,
}: PluginRunRetentionDialogProps) {
  const { t, locale } = useI18n();
  const [isLoadingSettings, setIsLoadingSettings] = useState(true);
  const [isSaving, setIsSaving] = useState(false);
  const [preview, setPreview] = useState<RunCleanupPreviewDto | null>(null);
  const [isLoadingPreview, setIsLoadingPreview] = useState(true);
  const [isConfirmOpen, setIsConfirmOpen] = useState(false);
  const [isCleaning, setIsCleaning] = useState(false);
  const [notice, setNotice] = useState<string | null>(null);
  const [report, setReport] = useState<RunCleanupReportDto | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let active = true;
    Promise.all([getJobRetentionPolicy(), previewUnreferencedPluginRuns()])
      .then(([loadedSettings, loadedPreview]) => {
        if (!active) return;
        onSettingsChanged(loadedSettings);
        setPreview(loadedPreview);
      })
      .catch((err) => {
        if (active) setError(formatErrorMessage(err));
      })
      .finally(() => {
        if (!active) return;
        setIsLoadingSettings(false);
        setIsLoadingPreview(false);
      });
    return () => {
      active = false;
    };
  }, [onSettingsChanged]);

  const handleSelectPolicy = async (nextPolicy: JobRetentionPolicy) => {
    setIsSaving(true);
    setError(null);
    setNotice(null);
    try {
      const updated = await setJobRetentionPolicy(nextPolicy);
      onSettingsChanged(updated);
      if (updated.source === "env" && updated.env_days !== null) {
        setNotice(
          t("plugins.retention.savedWhileEnvNotice", {
            env: ENV_VAR_NAME,
            count: updated.env_days,
          }),
        );
      } else {
        setNotice(t("plugins.retention.savedNotice"));
      }
    } catch (err) {
      setError(formatErrorMessage(err));
    } finally {
      setIsSaving(false);
    }
  };

  const handleConfirmCleanup = async () => {
    setIsConfirmOpen(false);
    setIsCleaning(true);
    setError(null);
    setReport(null);
    try {
      const result = await cleanupUnreferencedPluginRuns();
      setReport(result);
      setIsLoadingPreview(true);
      const refreshedPreview = await previewUnreferencedPluginRuns();
      setPreview(refreshedPreview);
    } catch (err) {
      setError(formatErrorMessage(err));
    } finally {
      setIsCleaning(false);
      setIsLoadingPreview(false);
    }
  };

  const previewCount = preview?.candidate_count ?? 0;
  const previewSize = formatBytes(locale, preview?.total_bytes ?? 0);
  const envDays = settings?.env_days ?? null;
  const isCorrupt = settings?.config_status === "corrupt";
  const isEnvOverride = settings?.source === "env" && envDays !== null;

  return (
    <>
      <Dialog
        isOpen
        onClose={onClose}
        title={t("plugins.retention.dialogTitle")}
        icon="database"
        canOutsideClickClose={!isCleaning}
        canEscapeKeyClose={!isCleaning}
      >
        <DialogBody>
          {error && (
            <Callout intent={Intent.DANGER} style={{ marginBottom: 12 }}>
              {error}
            </Callout>
          )}

          {isCorrupt && (
            <Callout
              intent={Intent.WARNING}
              title={t("plugins.retention.corruptTitle")}
              style={{ marginBottom: 12 }}
            >
              {isEnvOverride
                ? t("plugins.retention.corruptWithEnvBody", {
                    env: ENV_VAR_NAME,
                    days: envDays,
                  })
                : t("plugins.retention.corruptBody")}
            </Callout>
          )}

          {isEnvOverride && (
            <Callout
              intent={Intent.PRIMARY}
              title={t("plugins.retention.envTitle")}
              style={{ marginBottom: 12 }}
            >
              {t("plugins.retention.envBody", { env: ENV_VAR_NAME, count: envDays })}
            </Callout>
          )}

          {notice && (
            <Callout intent={Intent.SUCCESS} style={{ marginBottom: 12 }}>
              {notice}
            </Callout>
          )}

          <div style={{ marginBottom: 14 }}>
            <RadioGroup
              label={<strong>{t("plugins.retention.sectionAuto")}</strong>}
              selectedValue={settings?.policy ?? ""}
              disabled={isLoadingSettings || isSaving}
              onChange={(event) => {
                const value = event.currentTarget.value as JobRetentionPolicy;
                if (value) void handleSelectPolicy(value);
              }}
            >
              <Radio label={t("plugins.retention.option7Days")} value="7_days" />
              <Radio label={t("plugins.retention.option30Days")} value="30_days" />
              <Radio label={t("plugins.retention.optionNever")} value="never" />
            </RadioGroup>
            <p className="bp6-text-muted" style={{ fontSize: 12, margin: "6px 0 0" }}>
              {t("plugins.retention.autoHelp")}
            </p>
          </div>

          <Divider style={{ margin: "14px 0" }} />

          <div>
            <p style={{ margin: "0 0 8px" }}>
              <strong>{t("plugins.retention.sectionManual")}</strong>
            </p>
            <p className="bp6-text-muted" style={{ fontSize: 12, margin: "0 0 6px" }}>
              {t("plugins.retention.manualNoteSession")}
            </p>
            <p className="bp6-text-muted" style={{ fontSize: 12, margin: "0 0 12px" }}>
              {t("plugins.retention.manualNoteRoots")}
            </p>

            {isLoadingPreview ? (
              <div
                style={{
                  display: "flex",
                  alignItems: "center",
                  gap: 8,
                  marginBottom: 12,
                  fontSize: 13,
                }}
              >
                <Spinner size={16} />
                <span>{t("plugins.retention.previewLoading")}</span>
              </div>
            ) : (
              <Callout intent={Intent.NONE} style={{ marginBottom: 12 }}>
                {previewCount === 0
                  ? t("plugins.retention.previewEmpty")
                  : t("plugins.retention.previewReady", {
                      count: previewCount,
                      size: previewSize,
                    })}
              </Callout>
            )}

            {report && (
              <div style={{ marginBottom: 12 }}>
                <Callout intent={report.removed_count > 0 ? Intent.SUCCESS : Intent.NONE}>
                  {report.removed_count > 0
                    ? t("plugins.retention.cleanupDone", {
                        count: report.removed_count,
                        size: formatBytes(locale, report.freed_bytes),
                      })
                    : t("plugins.retention.cleanupNoneRemoved")}
                </Callout>
                {report.failed_count > 0 && (
                  <Callout intent={Intent.WARNING} style={{ marginTop: 8 }}>
                    {t("plugins.retention.cleanupPartialFail", { count: report.failed_count })}
                  </Callout>
                )}
              </div>
            )}

            <Button
              icon="trash"
              intent={Intent.DANGER}
              text={
                previewCount > 0
                  ? t("plugins.retention.cleanupActionCount", { count: previewCount })
                  : t("plugins.retention.cleanupAction")
              }
              disabled={isLoadingPreview || isCleaning || previewCount === 0}
              loading={isCleaning}
              onClick={() => setIsConfirmOpen(true)}
            />
          </div>
        </DialogBody>
        <DialogFooter
          actions={<Button text={t("common.close")} disabled={isCleaning} onClick={onClose} />}
        />
      </Dialog>

      <Alert
        isOpen={isConfirmOpen}
        cancelButtonText={t("common.cancel")}
        confirmButtonText={t("plugins.retention.confirmAction")}
        intent={Intent.DANGER}
        icon="trash"
        onCancel={() => setIsConfirmOpen(false)}
        onConfirm={() => void handleConfirmCleanup()}
      >
        <p style={{ marginBottom: 6 }}>
          <strong>{t("plugins.retention.confirmTitle")}</strong>
        </p>
        <p style={{ margin: 0 }}>
          {t("plugins.retention.confirmBody", { count: previewCount, size: previewSize })}
        </p>
      </Alert>
    </>
  );
}
