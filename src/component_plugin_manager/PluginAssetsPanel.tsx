import { useCallback, useEffect, useRef, useState } from "react";
import { Alert, Button, Callout, Intent, ProgressBar } from "@blueprintjs/core";
import { listen } from "@tauri-apps/api/event";
import { useI18n } from "../lib/i18n";
import { formatBytes } from "../lib/i18n/format";
import { BACKGROUND_TASK_EVENT, isLive, type TaskSnapshot } from "../lib/backgroundTasks";
import {
  downloadPluginAssets,
  formatErrorMessage,
  getPluginAssets,
  type PluginAssetStatus,
} from "./pluginCommands";

interface PluginAssetsPanelProps {
  pluginId: string;
  /** Called once a download finished, so the caller can re-run the health check. */
  onDownloaded: () => void;
}

/** Shown for a plugin that declares `assets:`: what is missing and a confirmed download. */
export function PluginAssetsPanel({ pluginId, onDownloaded }: PluginAssetsPanelProps) {
  const { t, locale } = useI18n();
  const [assets, setAssets] = useState<PluginAssetStatus[]>([]);
  const [task, setTask] = useState<TaskSnapshot | null>(null);
  const [confirming, setConfirming] = useState(false);
  const [error, setError] = useState<string | null>(null);
  // Kept in a ref so a new callback each render does not re-subscribe.
  const onDownloadedRef = useRef(onDownloaded);
  useEffect(() => {
    onDownloadedRef.current = onDownloaded;
  }, [onDownloaded]);

  const refresh = useCallback(async () => {
    try {
      setAssets(await getPluginAssets(pluginId));
    } catch {
      setAssets([]);
    }
  }, [pluginId]);

  // The parent remounts this panel per plugin (`key`), so state starts fresh.
  useEffect(() => {
    let active = true;
    getPluginAssets(pluginId)
      .then((list) => {
        if (active) setAssets(list);
      })
      .catch(() => undefined);
    return () => {
      active = false;
    };
  }, [pluginId]);

  useEffect(() => {
    let active = true;
    const scope = `plugin-assets:${pluginId}`;
    const subscription = listen<TaskSnapshot>(BACKGROUND_TASK_EVENT, ({ payload }) => {
      if (!active || payload.kind !== "plugin_asset_download" || payload.sessionId !== scope) {
        return;
      }
      setTask(payload);
      if (isLive(payload.state)) return;
      if (payload.state === "failed") setError(payload.error);
      void refresh().then(() => {
        if (payload.state === "done") onDownloadedRef.current();
      });
    });
    return () => {
      active = false;
      void subscription.then((stop) => stop()).catch(() => undefined);
    };
  }, [pluginId, refresh]);

  if (assets.length === 0) return null;

  const missing = assets.filter((asset) => !asset.present);
  const missingBytes = missing.reduce((sum, asset) => sum + asset.sizeBytes, 0);
  const size = formatBytes(locale, missingBytes);
  const downloading = task !== null && isLive(task.state);
  const percent =
    downloading && task.total > 0 ? Math.min(100, Math.round((task.done / task.total) * 100)) : 0;

  const startDownload = async () => {
    setConfirming(false);
    setError(null);
    try {
      setTask(await downloadPluginAssets(pluginId));
    } catch (err) {
      setError(formatErrorMessage(err));
      void refresh();
    }
  };

  return (
    <Callout
      intent={missing.length === 0 ? Intent.SUCCESS : Intent.WARNING}
      title={t("plugins.assets.title")}
      icon="cloud-download"
      style={{ marginBottom: 16 }}
    >
      {missing.length === 0 ? (
        t("plugins.assets.ready")
      ) : (
        <>
          <p style={{ marginBottom: 8 }}>{t("plugins.assets.missing", { size })}</p>
          {downloading ? (
            <>
              <ProgressBar value={percent / 100} intent={Intent.PRIMARY} />
              <p className="bp6-text-muted" style={{ marginTop: 4, marginBottom: 0 }}>
                {t("plugins.assets.downloading", { percent })}
              </p>
            </>
          ) : (
            <Button
              icon="download"
              intent={Intent.PRIMARY}
              text={t("plugins.assets.download", { size })}
              onClick={() => setConfirming(true)}
            />
          )}
        </>
      )}
      {error && (
        <p style={{ marginTop: 8, marginBottom: 0 }}>{t("plugins.assets.failed", { error })}</p>
      )}
      <Alert
        isOpen={confirming}
        icon="cloud-download"
        intent={Intent.PRIMARY}
        confirmButtonText={t("plugins.assets.confirmAction")}
        cancelButtonText={t("plugins.assets.cancel")}
        onConfirm={() => void startDownload()}
        onCancel={() => setConfirming(false)}
      >
        <p>
          <strong>{t("plugins.assets.confirmTitle")}</strong>
        </p>
        <p>{t("plugins.assets.confirmBody")}</p>
        <ul>
          {missing.map((asset) => (
            <li key={asset.path}>
              {t("plugins.assets.confirmFile", {
                path: asset.path,
                size: formatBytes(locale, asset.sizeBytes),
                host: asset.host,
              })}
            </li>
          ))}
        </ul>
      </Alert>
    </Callout>
  );
}
