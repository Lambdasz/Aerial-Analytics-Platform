import { useEffect, useState, useMemo, useCallback } from "react";
import { invoke } from "@tauri-apps/api/core";
import {
  Alert,
  Button,
  Card,
  Elevation,
  InputGroup,
  NonIdealState,
  Spinner,
  Switch,
  Tag,
  Intent,
  Callout,
} from "@blueprintjs/core";
import { open } from "@tauri-apps/plugin-dialog";
import type { TaskSnapshot } from "../lib/backgroundTasks";
import { useI18n } from "../lib/i18n";
import { Rich } from "../lib/i18n/Rich";
import {
  getInstalledPlugins,
  reloadPlugins,
  setPluginStatus,
  setPluginsStatus,
  checkPluginHealth,
  getPluginDetails,
  installPlugin,
  removePlugin,
  getJobRetentionPolicy,
  formatErrorMessage,
} from "./pluginCommands";
import { fileNameOf } from "./batchRunUtils";
import { PluginBatchRunDialog } from "./PluginBatchRunDialog";
import { PluginExecutionModal, type PluginExecutionTarget } from "./PluginExecutionModal";
import { PluginContractModal } from "./PluginContractModal";
import { PluginConfigModal } from "./PluginConfigModal";
import { PluginRunRetentionDialog } from "./PluginRunRetentionDialog";
import { PluginAssetsPanel } from "./PluginAssetsPanel";
import { PluginResultCard } from "./PluginResultCard";
import type {
  PluginSummary,
  HealthStatusDto,
  PluginDetailsDto,
  RetentionSettingsDto,
  StandardJobResult,
} from "../types/plugin";
import { photoFrameArgs } from "../modules/module-03/lib/photoFootprint";
import "./PluginManager.css";

export function PluginManager() {
  const { t, formatTime } = useI18n();
  const [plugins, setPlugins] = useState<PluginSummary[]>([]);
  const [isLoading, setIsLoading] = useState<boolean>(true);
  const [isInstalling, setIsInstalling] = useState<boolean>(false);
  const [isRemoving, setIsRemoving] = useState<boolean>(false);
  const [isBulkToggling, setIsBulkToggling] = useState<boolean>(false);
  const [isConfirmRemoveOpen, setIsConfirmRemoveOpen] = useState<boolean>(false);
  const [errorNotice, setErrorNotice] = useState<string | null>(null);
  const [successNotice, setSuccessNotice] = useState<string | null>(null);
  const [searchQuery, setSearchQuery] = useState<string>("");
  const [categoryFilter, setCategoryFilter] = useState<string>("ALL");
  const [statusFilter, setStatusFilter] = useState<"ALL" | "ENABLED" | "DISABLED">("ALL");

  const [selectedPluginId, setSelectedPluginId] = useState<string | null>(null);
  const [healthCheckingId, setHealthCheckingId] = useState<string | null>(null);
  const [healthResults, setHealthResults] = useState<Record<string, HealthStatusDto>>({});

  // Execution state: plugin id + image chosen for the run
  const [execPluginId, setExecPluginId] = useState<string | null>(null);
  const [execTarget, setExecTarget] = useState<PluginExecutionTarget | null>(null);
  const [lastResult, setLastResult] = useState<StandardJobResult | null>(null);
  const [publishNotice, setPublishNotice] = useState<string | null>(null);
  const [publishFailed, setPublishFailed] = useState(false);

  // Unified run dialog state (single plugin, subset, or all enabled plugins)
  const [isBatchDialogOpen, setIsBatchDialogOpen] = useState<boolean>(false);

  // Details modal state
  const [detailsPlugin, setDetailsPlugin] = useState<PluginDetailsDto | null>(null);
  const [isLoadingDetails, setIsLoadingDetails] = useState<boolean>(false);
  const [isDetailsOpen, setIsDetailsOpen] = useState<boolean>(false);

  // Configure defaults modal state
  const [configPluginId, setConfigPluginId] = useState<string | null>(null);

  // Run retention & cleanup modal state
  const [isRetentionDialogOpen, setIsRetentionDialogOpen] = useState<boolean>(false);
  const [retentionSettings, setRetentionSettings] = useState<RetentionSettingsDto | null>(null);

  // 1. Fetch installed plugins (rescan = true rescans plugins directory from disk)
  const loadPlugins = useCallback(async (selectId?: string, rescan?: boolean) => {
    setIsLoading(true);
    setErrorNotice(null);
    try {
      const data = rescan ? await reloadPlugins() : await getInstalledPlugins();
      setPlugins(data);
      if (selectId) {
        setSelectedPluginId(selectId);
      } else if (data.length > 0) {
        setSelectedPluginId((prev) =>
          prev && data.some((p) => p.id === prev) ? prev : data[0].id,
        );
      } else {
        setSelectedPluginId(null);
      }
    } catch (err) {
      setErrorNotice(formatErrorMessage(err));
    } finally {
      setIsLoading(false);
    }
  }, []);

  useEffect(() => {
    void loadPlugins();
    void getJobRetentionPolicy()
      .then(setRetentionSettings)
      .catch(() => undefined);
  }, [loadPlugins]);

  /**
   * Re-runs every plugin healthcheck once the list is loaded.
   *
   * The backend persists the last healthcheck in `plugin_state.yaml` and
   * never re-evaluates at startup, so a stale "unhealthy" stays on screen
   * forever until someone clicks the button. Checking on load keeps the
   * summary honest and surfaces genuinely broken plugins immediately.
   */
  useEffect(() => {
    if (plugins.length === 0) return;
    let cancelled = false;
    const ids = plugins.map((plugin) => plugin.id);

    const refresh = async () => {
      for (const id of ids) {
        if (cancelled) return;
        try {
          const health = await checkPluginHealth(id);
          if (cancelled) return;
          setHealthResults((prev) => ({ ...prev, [id]: health }));
          setPlugins((prev) =>
            prev.map((plugin) =>
              plugin.id === id
                ? {
                    ...plugin,
                    health_status: health.status === "healthy" ? "healthy" : "unhealthy",
                  }
                : plugin,
            ),
          );
        } catch (err) {
          if (cancelled) return;
          setHealthResults((prev) => ({
            ...prev,
            [id]: {
              status: "unhealthy",
              plugin_id: id,
              version: "unknown",
              error: formatErrorMessage(err),
            },
          }));
          setPlugins((prev) =>
            prev.map((plugin) =>
              plugin.id === id ? { ...plugin, health_status: "unhealthy" } : plugin,
            ),
          );
        }
      }
    };

    void refresh();
    return () => {
      cancelled = true;
    };
    // Keyed on the count: health updates replace the array identity, which
    // would restart the sweep forever.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [plugins.length]);

  // 2. Optimistic Toggle with Rollback
  const handleToggle = async (pluginId: string, currentEnabled: boolean) => {
    const nextEnabled = !currentEnabled;

    // Optimistic UI update
    setPlugins((prev) => prev.map((p) => (p.id === pluginId ? { ...p, enabled: nextEnabled } : p)));

    try {
      await setPluginStatus(pluginId, nextEnabled);
    } catch (err) {
      // Rollback on error
      setPlugins((prev) =>
        prev.map((p) => (p.id === pluginId ? { ...p, enabled: currentEnabled } : p)),
      );
      setErrorNotice(
        t("plugins.notice.toggleFailed", { id: pluginId, error: formatErrorMessage(err) }),
      );
    }
  };

  // 3. Health Check Trigger
  const handleHealthCheck = async (pluginId: string) => {
    setHealthCheckingId(pluginId);
    try {
      const health = await checkPluginHealth(pluginId);
      setHealthResults((prev) => ({ ...prev, [pluginId]: health }));
      setPlugins((prev) =>
        prev.map((p) =>
          p.id === pluginId
            ? { ...p, health_status: health.status === "healthy" ? "healthy" : "unhealthy" }
            : p,
        ),
      );
    } catch (err) {
      setHealthResults((prev) => ({
        ...prev,
        [pluginId]: {
          status: "unhealthy",
          plugin_id: pluginId,
          version: "unknown",
          error: formatErrorMessage(err),
        },
      }));
      setPlugins((prev) =>
        prev.map((p) => (p.id === pluginId ? { ...p, health_status: "unhealthy" } : p)),
      );
    } finally {
      setHealthCheckingId(null);
    }
  };

  // 4. Install Plugin from .zip archive via system dialog
  const handleInstallPlugin = async () => {
    setErrorNotice(null);
    setSuccessNotice(null);
    try {
      const selected = await open({
        multiple: false,
        directory: false,
        filters: [{ name: t("plugins.install.archiveFilter"), extensions: ["zip"] }],
      });

      if (!selected) return;

      const archivePath = typeof selected === "string" ? selected : selected[0];
      if (!archivePath) return;

      setIsInstalling(true);
      const installed = await installPlugin(archivePath);
      setSuccessNotice(
        t("plugins.notice.installed", { name: installed.name, version: installed.version }),
      );
      await loadPlugins(installed.id, true);
    } catch (err) {
      setErrorNotice(t("plugins.notice.installFailed", { error: formatErrorMessage(err) }));
    } finally {
      setIsInstalling(false);
    }
  };

  // 5. Remove Plugin with confirmation
  const handleConfirmRemove = async () => {
    if (!selectedPlugin) return;
    const pluginToRemove = selectedPlugin;
    setIsConfirmRemoveOpen(false);
    setIsRemoving(true);
    setErrorNotice(null);
    setSuccessNotice(null);
    try {
      await removePlugin(pluginToRemove.id);
      setSuccessNotice(t("plugins.notice.removed", { name: pluginToRemove.name }));
      await loadPlugins(undefined, true);
    } catch (err) {
      setErrorNotice(
        t("plugins.notice.removeFailed", {
          name: pluginToRemove.name,
          error: formatErrorMessage(err),
        }),
      );
    } finally {
      setIsRemoving(false);
    }
  };

  // 6. View Plugin Details / Inspect schemas
  const handleInspectDetails = async (pluginId: string) => {
    setIsLoadingDetails(true);
    setIsDetailsOpen(true);
    try {
      const details = await getPluginDetails(pluginId);
      setDetailsPlugin(details);
    } catch (err) {
      setErrorNotice(formatErrorMessage(err));
      setIsDetailsOpen(false);
    } finally {
      setIsLoadingDetails(false);
    }
  };

  // 5. Run plugin(s): open unified Project / Session / Image dialog
  const handleOpenBatchDialog = () => {
    setErrorNotice(null);
    setIsBatchDialogOpen(true);
  };

  const handleBatchStarted = (snapshot: TaskSnapshot) => {
    setSuccessNotice(
      snapshot.skipped > 0
        ? t("plugins.notice.batchStartedSkipped", {
            title: snapshot.title,
            count: snapshot.total,
            skipped: snapshot.skipped,
          })
        : t("plugins.notice.batchStarted", {
            title: snapshot.title,
            count: snapshot.total,
          }),
    );
  };

  const handleBulkToggle = async (targetIds: string[], enabled: boolean) => {
    if (targetIds.length === 0) return;
    setErrorNotice(null);
    setIsBulkToggling(true);
    const idSet = new Set(targetIds);
    const previousEnabledById = new Map(plugins.map((plugin) => [plugin.id, plugin.enabled]));

    setPlugins((prev) =>
      prev.map((plugin) => (idSet.has(plugin.id) ? { ...plugin, enabled } : plugin)),
    );

    try {
      const updated = await setPluginsStatus(targetIds, enabled);
      const updatedById = new Map(updated.map((summary) => [summary.id, summary]));
      setPlugins((prev) =>
        prev.map((plugin) => {
          const fresh = updatedById.get(plugin.id);
          return fresh ? { ...fresh, health_status: plugin.health_status } : plugin;
        }),
      );
    } catch (err) {
      setPlugins((prev) =>
        prev.map((plugin) =>
          idSet.has(plugin.id)
            ? { ...plugin, enabled: previousEnabledById.get(plugin.id) ?? plugin.enabled }
            : plugin,
        ),
      );
      setErrorNotice(t("plugins.notice.bulkToggleFailed", { error: formatErrorMessage(err) }));
    } finally {
      setIsBulkToggling(false);
    }
  };

  /**
   * Pushes a finished run into Module 3 storage. The backend saves the
   * GeoJSON artifact as a spatial result and emits `spatial_result:saved`,
   * which Map Explorer listens to, so the layer appears without a reload.
   */
  const publishRun = async (
    result: StandardJobResult,
    pluginName: string,
    pluginId: string | null,
    target: PluginExecutionTarget | null,
  ) => {
    setPublishNotice(null);
    setPublishFailed(false);
    const structuredLayerName =
      target?.sessionName && target.imagePath
        ? `${pluginName} · ${target.sessionName} · ${fileNameOf(target.imagePath)}`
        : `${pluginName} · ${formatTime(new Date(), { hour: "2-digit", minute: "2-digit", second: "2-digit" })}`;
    try {
      const saved = await invoke<Array<{ layer_name: string }>>("publish_plugin_run", {
        result,
        layerName: structuredLayerName,
        imageId: target?.imageId ?? null,
        projectId: target?.projectId ?? null,
        sessionId: target?.sessionId ?? null,
        pluginId,
        photoFrame: photoFrameArgs(target?.photoFrame),
      });
      const names = saved.map((layer) => layer.layer_name);
      setPublishNotice(
        saved.length === 1
          ? t("plugins.publish.one", { name: names[0] })
          : t("plugins.publish.many", { count: saved.length, names: names.join(", ") }),
      );
    } catch (err) {
      setPublishFailed(true);
      setPublishNotice(t("plugins.publish.failed", { error: formatErrorMessage(err) }));
    }
  };

  // Computed categories & filtering
  const categories = useMemo(
    () => Array.from(new Set(plugins.map((p) => p.category).filter(Boolean))),
    [plugins],
  );

  const filteredPlugins = useMemo(() => {
    return plugins.filter((p) => {
      const matchesSearch =
        p.name.toLowerCase().includes(searchQuery.toLowerCase()) ||
        p.id.toLowerCase().includes(searchQuery.toLowerCase()) ||
        p.description.toLowerCase().includes(searchQuery.toLowerCase());

      const matchesCategory =
        categoryFilter === "ALL" || p.category.toLowerCase() === categoryFilter.toLowerCase();

      const matchesStatus =
        statusFilter === "ALL" ||
        (statusFilter === "ENABLED" && p.enabled) ||
        (statusFilter === "DISABLED" && !p.enabled);

      return matchesSearch && matchesCategory && matchesStatus;
    });
  }, [plugins, searchQuery, categoryFilter, statusFilter]);

  const selectedPlugin = useMemo(() => {
    return plugins.find((p) => p.id === selectedPluginId) ?? plugins[0] ?? null;
  }, [plugins, selectedPluginId]);

  const enabledPlugins = useMemo(() => plugins.filter((p) => p.enabled), [plugins]);
  const enabledCount = enabledPlugins.length;
  const filteredIds = useMemo(() => filteredPlugins.map((p) => p.id), [filteredPlugins]);
  const hasDisabledInView = filteredPlugins.some((p) => !p.enabled);
  const hasEnabledInView = filteredPlugins.some((p) => p.enabled);

  return (
    <main className="plugin-shell">
      <section className="plugin-content">
        <header className="topbar">
          <div style={{ minWidth: 0 }}>
            <p className="eyebrow">{t("plugins.page.eyebrow")}</p>
            <h1>{t("plugins.page.title")}</h1>
          </div>
          <div style={{ display: "flex", gap: 8, flexWrap: "wrap" }}>
            <Button
              icon="play"
              intent={Intent.SUCCESS}
              text={
                enabledCount > 0
                  ? t("plugins.action.runCount", { count: enabledCount })
                  : t("plugins.action.run")
              }
              disabled={enabledCount === 0}
              onClick={handleOpenBatchDialog}
            />
            <Button
              icon="cloud-upload"
              intent={Intent.PRIMARY}
              text={t("plugins.action.install")}
              onClick={() => void handleInstallPlugin()}
              loading={isInstalling}
            />
            <Button
              icon="refresh"
              text={t("plugins.action.reload")}
              onClick={() => void loadPlugins(undefined, true)}
              loading={isLoading}
            />
            <Button
              icon={retentionSettings?.config_status === "corrupt" ? "warning-sign" : "database"}
              intent={retentionSettings?.config_status === "corrupt" ? Intent.WARNING : Intent.NONE}
              text={t("plugins.retention.openButton")}
              onClick={() => setIsRetentionDialogOpen(true)}
            />
          </div>
        </header>

        {successNotice && (
          <Callout
            intent={Intent.SUCCESS}
            title={t("plugins.notice.success")}
            style={{ marginBottom: 16 }}
          >
            <div
              style={{
                display: "flex",
                justifyContent: "space-between",
                alignItems: "flex-start",
                gap: 8,
              }}
            >
              <span style={{ minWidth: 0, flex: 1, overflowWrap: "anywhere" }}>
                {successNotice}
              </span>
              <Button
                small
                minimal
                icon="cross"
                style={{ flexShrink: 0 }}
                onClick={() => setSuccessNotice(null)}
              />
            </div>
          </Callout>
        )}

        {errorNotice && (
          <Callout
            intent={Intent.DANGER}
            title={t("plugins.notice.notice")}
            style={{ marginBottom: 16 }}
          >
            <div
              style={{
                display: "flex",
                justifyContent: "space-between",
                alignItems: "flex-start",
                gap: 8,
              }}
            >
              <span style={{ minWidth: 0, flex: 1, overflowWrap: "anywhere" }}>{errorNotice}</span>
              <Button
                small
                minimal
                icon="cross"
                style={{ flexShrink: 0 }}
                onClick={() => setErrorNotice(null)}
              />
            </div>
          </Callout>
        )}

        <section className="stats-grid" aria-label={t("plugins.stats.label")}>
          <div>
            <span>{t("plugins.stats.installed")}</span>
            <strong>{plugins.length}</strong>
          </div>
          <div>
            <span>{t("plugins.stats.enabled")}</span>
            <strong>{enabledCount}</strong>
          </div>
          <div>
            <span>{t("plugins.stats.runtimeTypes")}</span>
            <strong>
              {Array.from(new Set(plugins.map((p) => p.runtime_type))).join(", ") || "-"}
            </strong>
          </div>
          <div>
            <span>{t("plugins.stats.health")}</span>
            <strong>
              {t("plugins.stats.healthy", {
                count: plugins.filter((p) => p.health_status === "healthy").length,
              })}
            </strong>
          </div>
        </section>

        {/* Filter controls */}
        <div className="plugin-filters">
          <div style={{ flex: "1 1 240px" }}>
            <InputGroup
              leftIcon="search"
              placeholder={t("plugins.filter.searchPlaceholder")}
              value={searchQuery}
              onChange={(e) => setSearchQuery(e.target.value)}
              fill
            />
          </div>
          <div style={{ display: "flex", gap: 6, alignItems: "center", flexWrap: "wrap" }}>
            <span className="bp6-text-muted" style={{ fontSize: "0.85em" }}>
              {t("plugins.filter.category")}
            </span>
            <Button
              small
              minimal={categoryFilter !== "ALL"}
              intent={categoryFilter === "ALL" ? Intent.PRIMARY : Intent.NONE}
              text={t("plugins.filter.all")}
              onClick={() => setCategoryFilter("ALL")}
            />
            {categories.map((cat) => (
              <Button
                key={cat}
                small
                minimal={categoryFilter !== cat}
                intent={categoryFilter === cat ? Intent.PRIMARY : Intent.NONE}
                text={cat}
                onClick={() => setCategoryFilter(cat)}
              />
            ))}
          </div>
          <div style={{ display: "flex", gap: 6, alignItems: "center", flexWrap: "wrap" }}>
            <span className="bp6-text-muted" style={{ fontSize: "0.85em" }}>
              {t("plugins.filter.status")}
            </span>
            <Button
              small
              minimal={statusFilter !== "ALL"}
              intent={statusFilter === "ALL" ? Intent.PRIMARY : Intent.NONE}
              text={t("plugins.filter.all")}
              onClick={() => setStatusFilter("ALL")}
            />
            <Button
              small
              minimal={statusFilter !== "ENABLED"}
              intent={statusFilter === "ENABLED" ? Intent.PRIMARY : Intent.NONE}
              text={t("plugins.stats.enabled")}
              onClick={() => setStatusFilter("ENABLED")}
            />
            <Button
              small
              minimal={statusFilter !== "DISABLED"}
              intent={statusFilter === "DISABLED" ? Intent.PRIMARY : Intent.NONE}
              text={t("plugins.status.disabled")}
              onClick={() => setStatusFilter("DISABLED")}
            />
          </div>
        </div>

        {isLoading ? (
          <div style={{ padding: "64px 0", textAlign: "center" }}>
            <Spinner size={48} />
            <p className="bp6-text-muted" style={{ marginTop: 12 }}>
              {t("plugins.page.scanning")}
            </p>
          </div>
        ) : plugins.length === 0 ? (
          <NonIdealState
            icon="box"
            title={t("plugins.page.emptyTitle")}
            description={t("plugins.page.emptyDescription")}
            action={
              <div style={{ display: "flex", gap: 8, flexWrap: "wrap" }}>
                <Button
                  icon="cloud-upload"
                  intent={Intent.PRIMARY}
                  text={t("plugins.action.install")}
                  onClick={() => void handleInstallPlugin()}
                  loading={isInstalling}
                />
                <Button
                  icon="refresh"
                  text={t("plugins.action.scanAgain")}
                  onClick={() => void loadPlugins(undefined, true)}
                />
              </div>
            }
          />
        ) : (
          <section className="manager-grid">
            <div className="plugin-panel">
              <div className="panel-heading">
                <div style={{ minWidth: 0 }}>
                  <h2>{t("plugins.list.title", { count: filteredPlugins.length })}</h2>
                  <p>{t("plugins.list.subtitle")}</p>
                </div>
                <div style={{ display: "flex", gap: 6, flexWrap: "wrap", flexShrink: 0 }}>
                  <Button
                    small
                    icon="tick-circle"
                    text={t("plugins.action.enableAll")}
                    loading={isBulkToggling}
                    disabled={filteredIds.length === 0 || !hasDisabledInView}
                    onClick={() => void handleBulkToggle(filteredIds, true)}
                  />
                  <Button
                    small
                    icon="disable"
                    text={t("plugins.action.disableAll")}
                    loading={isBulkToggling}
                    disabled={filteredIds.length === 0 || !hasEnabledInView}
                    onClick={() => void handleBulkToggle(filteredIds, false)}
                  />
                </div>
              </div>

              {filteredPlugins.length === 0 ? (
                <div style={{ padding: 32, textAlign: "center" }}>
                  <p className="bp6-text-muted">{t("plugins.list.noMatch")}</p>
                </div>
              ) : (
                <div className="plugin-list-scroll">
                  {filteredPlugins.map((plugin) => {
                    const health = healthResults[plugin.id];
                    const isSelected = selectedPlugin?.id === plugin.id;
                    const isHealthy = health
                      ? health.status === "healthy"
                      : plugin.health_status === "healthy";

                    return (
                      <Card
                        key={plugin.id}
                        className="plugin-card"
                        interactive
                        elevation={isSelected ? Elevation.TWO : Elevation.ZERO}
                        style={{
                          borderLeft: isSelected
                            ? "4px solid var(--color-apple-blue, #0066cc)"
                            : "4px solid transparent",
                          backgroundColor: isSelected ? "rgba(19, 124, 189, 0.05)" : undefined,
                        }}
                        onClick={() => setSelectedPluginId(plugin.id)}
                      >
                        <div className="plugin-card-main">
                          <div className="plugin-card-title-row">
                            <strong className="plugin-card-name">{plugin.name}</strong>
                            <Tag minimal round>
                              v{plugin.version}
                            </Tag>
                            <Tag minimal intent={isHealthy ? Intent.SUCCESS : Intent.WARNING}>
                              {plugin.runtime_type}
                            </Tag>
                            {plugin.category && (
                              <Tag minimal intent={Intent.PRIMARY} multiline>
                                {plugin.category}
                              </Tag>
                            )}
                          </div>
                          <p className="bp6-text-muted plugin-card-desc">{plugin.description}</p>
                        </div>

                        <div className="plugin-card-actions">
                          <Button
                            small
                            minimal
                            icon="pulse"
                            title={t("plugins.list.healthTitle")}
                            loading={healthCheckingId === plugin.id}
                            onClick={(e) => {
                              e.stopPropagation();
                              void handleHealthCheck(plugin.id);
                            }}
                          />
                          <Switch
                            checked={plugin.enabled}
                            disabled={isBulkToggling}
                            onChange={(e) => {
                              e.stopPropagation();
                              void handleToggle(plugin.id, plugin.enabled);
                            }}
                            style={{ marginBottom: 0 }}
                          />
                        </div>
                      </Card>
                    );
                  })}
                </div>
              )}
            </div>

            {selectedPlugin && (
              <aside className="details-panel">
                <p className="eyebrow">{t("plugins.details.eyebrow")}</p>
                <h2>{selectedPlugin.name}</h2>
                <p className="version">
                  v{selectedPlugin.version} ·{" "}
                  <span className={selectedPlugin.enabled ? "status-ready" : "status-disabled"}>
                    {selectedPlugin.enabled
                      ? t("plugins.status.ready")
                      : t("plugins.status.disabled")}
                  </span>
                </p>

                <div style={{ margin: "12px 0", display: "flex", gap: 6, flexWrap: "wrap" }}>
                  <Tag intent={selectedPlugin.enabled ? Intent.SUCCESS : Intent.NONE} multiline>
                    {selectedPlugin.enabled
                      ? t("plugins.status.active")
                      : t("plugins.status.disabled")}
                  </Tag>
                  <Tag intent={Intent.PRIMARY} multiline>
                    {t("plugins.details.runtime", { value: selectedPlugin.runtime_type })}
                  </Tag>
                  <Tag multiline>
                    {t("plugins.details.category", {
                      value: selectedPlugin.category || t("plugins.details.general"),
                    })}
                  </Tag>
                  <Tag multiline>
                    {t("plugins.details.author", {
                      value: selectedPlugin.author || t("plugins.details.platform"),
                    })}
                  </Tag>
                </div>

                <p className="details-copy">{selectedPlugin.description}</p>

                {selectedPlugin.tags.length > 0 && (
                  <div style={{ marginBottom: 16 }}>
                    <span
                      className="bp6-text-muted"
                      style={{ fontSize: "0.8em", display: "block", marginBottom: 4 }}
                    >
                      {t("plugins.details.tags")}
                    </span>
                    <div style={{ display: "flex", gap: 4, flexWrap: "wrap" }}>
                      {selectedPlugin.tags.map((tag) => (
                        <Tag key={tag} minimal round multiline>
                          {tag}
                        </Tag>
                      ))}
                    </div>
                  </div>
                )}

                {healthResults[selectedPlugin.id] && (
                  <Callout
                    intent={
                      healthResults[selectedPlugin.id].status === "healthy"
                        ? Intent.SUCCESS
                        : Intent.DANGER
                    }
                    title={t("plugins.details.healthcheck", {
                      status:
                        healthResults[selectedPlugin.id].status === "healthy"
                          ? t("plugins.health.healthy")
                          : t("plugins.health.unhealthy"),
                    })}
                    style={{ marginBottom: 16 }}
                  >
                    {healthResults[selectedPlugin.id].error || t("plugins.details.healthOk")}
                  </Callout>
                )}

                <PluginAssetsPanel
                  key={selectedPlugin.id}
                  pluginId={selectedPlugin.id}
                  onDownloaded={() => void handleHealthCheck(selectedPlugin.id)}
                />

                {publishNotice && (
                  <Callout
                    intent={publishFailed ? Intent.WARNING : Intent.SUCCESS}
                    title={
                      publishFailed ? t("shell.module.mapExplorer") : t("plugins.publish.title")
                    }
                    style={{ marginBottom: 16 }}
                  >
                    {publishNotice}
                  </Callout>
                )}

                {lastResult && (
                  <PluginResultCard result={lastResult} onClear={() => setLastResult(null)} />
                )}

                <Button
                  icon="pulse"
                  text={t("plugins.action.healthcheck")}
                  loading={healthCheckingId === selectedPlugin.id}
                  onClick={() => void handleHealthCheck(selectedPlugin.id)}
                  fill
                  style={{ marginTop: 16 }}
                />
                <Button
                  intent={Intent.PRIMARY}
                  text={t("plugins.action.inspect")}
                  icon="document-share"
                  onClick={() => void handleInspectDetails(selectedPlugin.id)}
                  fill
                  style={{ marginTop: 8 }}
                />
                <Button
                  intent={Intent.NONE}
                  text={t("plugins.action.configure")}
                  icon="cog"
                  onClick={() => setConfigPluginId(selectedPlugin.id)}
                  fill
                  style={{ marginTop: 8 }}
                />

                <Button
                  intent={Intent.DANGER}
                  icon="trash"
                  text={t("plugins.action.uninstall")}
                  onClick={() => setIsConfirmRemoveOpen(true)}
                  loading={isRemoving}
                  fill
                  style={{ marginTop: 8 }}
                />
              </aside>
            )}
          </section>
        )}

        {/* Unified Run Dialog (1 plugin, subset, or all enabled plugins) */}
        {isBatchDialogOpen && (
          <PluginBatchRunDialog
            isOpen
            enabledPlugins={enabledPlugins}
            onClose={() => setIsBatchDialogOpen(false)}
            onBatchStarted={handleBatchStarted}
            onOpenSinglePluginModal={(pluginId, target) => {
              setLastResult(null);
              setExecPluginId(pluginId);
              setExecTarget(target);
            }}
          />
        )}

        {/* Plugin Execution Modal */}
        {execPluginId && execTarget && (
          <PluginExecutionModal
            isOpen
            pluginId={execPluginId}
            target={execTarget}
            onClose={() => {
              setExecTarget(null);
              setExecPluginId(null);
            }}
            onSuccess={(result) => {
              const currentPluginId = execPluginId;
              const currentTarget = execTarget;
              const pluginName =
                plugins.find((plugin) => plugin.id === currentPluginId)?.name ?? "Plugin";
              setLastResult(result);
              setExecTarget(null);
              setExecPluginId(null);
              void publishRun(result, pluginName, currentPluginId, currentTarget);
            }}
          />
        )}

        {/* Contract Inspection Modal */}
        <PluginContractModal
          isOpen={isDetailsOpen}
          onClose={() => setIsDetailsOpen(false)}
          details={detailsPlugin}
          isLoading={isLoadingDetails}
        />

        {/* Configure Defaults Modal */}
        {configPluginId !== null && (
          <PluginConfigModal
            isOpen
            pluginId={configPluginId}
            pluginName={plugins.find((p) => p.id === configPluginId)?.name}
            onClose={() => setConfigPluginId(null)}
            onSaved={() => {
              void loadPlugins();
            }}
          />
        )}

        {/* Run Retention & Storage Modal */}
        {isRetentionDialogOpen && (
          <PluginRunRetentionDialog
            settings={retentionSettings}
            onSettingsChanged={setRetentionSettings}
            onClose={() => setIsRetentionDialogOpen(false)}
          />
        )}

        {/* Confirm Remove Alert Dialog */}
        <Alert
          isOpen={isConfirmRemoveOpen}
          cancelButtonText={t("common.cancel")}
          confirmButtonText={t("plugins.action.uninstall")}
          intent={Intent.DANGER}
          icon="trash"
          onCancel={() => setIsConfirmRemoveOpen(false)}
          onConfirm={() => {
            void handleConfirmRemove();
          }}
        >
          <p>
            <Rich
              text={t("plugins.uninstall.confirm")}
              values={{ name: <strong>{selectedPlugin?.name}</strong> }}
            />
          </p>
        </Alert>
      </section>
    </main>
  );
}
