import { Intent, Tag } from "@blueprintjs/core";

import type { TemporalPluginItemStatus, TemporalPluginStatusReport } from "../types/temporal";
import { useI18n } from "../../../lib/i18n";

function statusMeta(
  plugin: TemporalPluginItemStatus,
  t: ReturnType<typeof useI18n>["t"],
): { label: string; intent: Intent } {
  if (plugin.cachedBefore && plugin.cachedAfter) {
    return { label: t("m10.plugins.cached"), intent: Intent.SUCCESS };
  }
  if (plugin.ready && (plugin.cachedBefore || plugin.cachedAfter)) {
    return { label: t("m10.plugins.cachedPartial"), intent: Intent.PRIMARY };
  }
  if (plugin.ready) {
    return { label: t("m10.plugins.ready"), intent: Intent.PRIMARY };
  }
  if (plugin.installed && !plugin.enabled) {
    return { label: t("m10.plugins.disabled"), intent: Intent.NONE };
  }
  if (plugin.missingAssets.length > 0) {
    return { label: t("m10.plugins.missingAsset"), intent: Intent.WARNING };
  }
  return { label: t("m10.plugins.unavailable"), intent: Intent.WARNING };
}

export function PluginIntegrationBar({
  pluginStatus,
}: {
  pluginStatus: TemporalPluginStatusReport | null;
}) {
  const { t } = useI18n();
  if (!pluginStatus || pluginStatus.plugins.length === 0) return null;

  return (
    <div className="m10-plugin-bar">
      <div className="m10-plugin-bar__head">
        <span className="m10-plugin-bar__title">{t("m10.plugins.title")}</span>
        <span className="m10-plugin-bar__subtitle">{t("m10.plugins.subtitle")}</span>
      </div>
      <div className="m10-plugin-bar__list">
        {pluginStatus.plugins.map((plugin) => {
          const meta = statusMeta(plugin, t);
          return (
            <div
              key={plugin.pluginId}
              className="m10-plugin-chip"
              title={plugin.reason ?? `${plugin.name} (${plugin.pluginId})`}
            >
              <span className="m10-plugin-chip__name">{plugin.name}</span>
              <Tag minimal round intent={meta.intent}>
                {meta.label}
              </Tag>
              {plugin.reason && <span className="m10-plugin-chip__reason">{plugin.reason}</span>}
            </div>
          );
        })}
      </div>
    </div>
  );
}
