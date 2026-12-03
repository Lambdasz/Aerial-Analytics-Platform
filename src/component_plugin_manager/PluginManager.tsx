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
import {
  getInstalledPlugins,
  reloadPlugins,
  setPluginStatus,
  setPluginsStatus,
  checkPluginHealth,
  getPluginDetails,
  installPlugin,
  removePlugin,
  formatErrorMessage,
} from "./pluginCommands";
import { fileNameOf } from "./batchRunUtils";
import { PluginBatchRunDialog } from "./PluginBatchRunDialog";
import { PluginExecutionModal, type PluginExecutionTarget } from "./PluginExecutionModal";
import { PluginContractModal } from "./PluginContractModal";
import { PluginConfigModal } from "./PluginConfigModal";
import { PluginResultCard } from "./PluginResultCard";
import type {
  PluginSummary,
  HealthStatusDto,
  PluginDetailsDto,
  StandardJobResult,
} from "../types/plugin";
import "./PluginManager.css";

export function PluginManager() {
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

  // Unified batch / single run dialog state
  const [isBatchDialogOpen, setIsBatchDialogOpen] = useState<boolean>(false);
  const [batchFocusPlugin, setBatchFocusPlugin] = useState<PluginSummary | null>(null);

  // Details modal state
  const [detailsPlugin, setDetailsPlugin] = useState<PluginDetailsDto | null>(null);
  const [isLoadingDetails, setIsLoadingDetails] = useState<boolean>(false);
  const [isDetailsOpen, setIsDetailsOpen] = useState<boolean>(false);

  // Configure defaults modal state
  const [configPluginId, setConfigPluginId] = useState<string | null>(null);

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
      setErrorNotice(`Failed to update status for plugin ${pluginId}: ${formatErrorMessage(err)}`);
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
        filters: [{ name: "Plugin Archive", extensions: ["zip"] }],
      });

      if (!selected) return;

      const archivePath = typeof selected === "string" ? selected : selected[0];
      if (!archivePath) return;

      setIsInstalling(true);
      const installed = await installPlugin(archivePath);
      setSuccessNotice(
        `Plugin "${installed.name}" (v${installed.version}) installed successfully.`,
      );
      await loadPlugins(installed.id, true);
    } catch (err) {
      setErrorNotice(`Failed to install plugin: ${formatErrorMessage(err)}`);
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
      setSuccessNotice(`Plugin "${pluginToRemove.name}" has been uninstalled.`);
      await loadPlugins(undefined, true);
    } catch (err) {
      setErrorNotice(
        `Failed to remove plugin "${pluginToRemove.name}": ${formatErrorMessage(err)}`,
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
  const handleOpenBatchDialog = (focus: PluginSummary | null) => {
    setErrorNotice(null);
    setBatchFocusPlugin(focus);
    setIsBatchDialogOpen(true);
  };

  const handleBatchStarted = (snapshot: TaskSnapshot) => {
    const skippedNote =
      snapshot.skipped > 0 ? ` (${snapshot.skipped} file DNG mandiri dilewati)` : "";
    setSuccessNotice(
      `Analisis "${snapshot.title}" (${snapshot.total} proses${skippedNote}) sedang berjalan di panel Background Tasks di sidebar kiri.`,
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
      setErrorNotice(`Failed to update plugin statuses: ${formatErrorMessage(err)}`);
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
        : `${pluginName} · ${new Date().toLocaleTimeString()}`;
    try {
      const saved = await invoke<Array<{ layer_name: string }>>("publish_plugin_run", {
        result,
        layerName: structuredLayerName,
        imageId: target?.imageId ?? null,
        sessionId: target?.sessionId ?? null,
        pluginId,
      });
      const names = saved.map((layer) => layer.layer_name);
      setPublishNotice(
        saved.length === 1
          ? `Shown in Map Explorer as "${names[0]}"`
          : `Shown in Map Explorer as ${saved.length} layers: ${names.join(", ")}`,
      );
    } catch (err) {
      setPublishFailed(true);
      setPublishNotice(`Result not shown on the map: ${formatErrorMessage(err)}`);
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
            <p className="eyebrow">Module 02 · Extension Architecture</p>
            <h1>Plugin Manager</h1>
          </div>
          <div style={{ display: "flex", gap: 8, flexWrap: "wrap" }}>
            <Button
              icon="play"
              intent={Intent.SUCCESS}
              text={`Run Enabled Plugins (${enabledCount})`}
              disabled={enabledCount === 0}
              onClick={() => handleOpenBatchDialog(null)}
            />
            <Button
              icon="cloud-upload"
              intent={Intent.PRIMARY}
              text="Install Plugin"
              onClick={() => void handleInstallPlugin()}
              loading={isInstalling}
            />
            <Button
              icon="refresh"
              text="Reload Plugins"
              onClick={() => void loadPlugins(undefined, true)}
              loading={isLoading}
            />
          </div>
        </header>

        {successNotice && (
          <Callout intent={Intent.SUCCESS} title="Success" style={{ marginBottom: 16 }}>
            <div
              style={{
                display: "flex",
                justifyContent: "space-between",
                alignItems: "flex-start",
                gap: 8,
              }}
            >
              <span style={{ minWidth: 0, overflowWrap: "anywhere" }}>{successNotice}</span>
              <Button small minimal icon="cross" onClick={() => setSuccessNotice(null)} />
            </div>
          </Callout>
        )}

        {errorNotice && (
          <Callout intent={Intent.DANGER} title="Notice" style={{ marginBottom: 16 }}>
            <div
              style={{
                display: "flex",
                justifyContent: "space-between",
                alignItems: "flex-start",
                gap: 8,
              }}
            >
              <span style={{ minWidth: 0, overflowWrap: "anywhere" }}>{errorNotice}</span>
              <Button small minimal icon="cross" onClick={() => setErrorNotice(null)} />
            </div>
          </Callout>
        )}

        <section className="stats-grid" aria-label="Plugin summary">
          <div>
            <span>Installed</span>
            <strong>{plugins.length}</strong>
          </div>
          <div>
            <span>Enabled</span>
            <strong>{enabledCount}</strong>
          </div>
          <div>
            <span>Runtime Types</span>
            <strong>
              {Array.from(new Set(plugins.map((p) => p.runtime_type))).join(", ") || "-"}
            </strong>
          </div>
          <div>
            <span>Health Status</span>
            <strong>{plugins.filter((p) => p.health_status === "healthy").length} Healthy</strong>
          </div>
        </section>

        {/* Filter controls */}
        <div
          style={{
            display: "flex",
            gap: 12,
            marginBottom: 16,
            alignItems: "center",
            flexWrap: "wrap",
          }}
        >
          <div style={{ flex: "1 1 240px" }}>
            <InputGroup
              leftIcon="search"
              placeholder="Search plugins by name, ID, or description..."
              value={searchQuery}
              onChange={(e) => setSearchQuery(e.target.value)}
              fill
            />
          </div>
          <div style={{ display: "flex", gap: 6, alignItems: "center", flexWrap: "wrap" }}>
            <span className="bp6-text-muted" style={{ fontSize: "0.85em" }}>
              Category:
            </span>
            <Button
              small
              minimal={categoryFilter !== "ALL"}
              intent={categoryFilter === "ALL" ? Intent.PRIMARY : Intent.NONE}
              text="All"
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
              Status:
            </span>
            <Button
              small
              minimal={statusFilter !== "ALL"}
              intent={statusFilter === "ALL" ? Intent.PRIMARY : Intent.NONE}
              text="All"
              onClick={() => setStatusFilter("ALL")}
            />
            <Button
              small
              minimal={statusFilter !== "ENABLED"}
              intent={statusFilter === "ENABLED" ? Intent.PRIMARY : Intent.NONE}
              text="Enabled"
              onClick={() => setStatusFilter("ENABLED")}
            />
            <Button
              small
              minimal={statusFilter !== "DISABLED"}
              intent={statusFilter === "DISABLED" ? Intent.PRIMARY : Intent.NONE}
              text="Disabled"
              onClick={() => setStatusFilter("DISABLED")}
            />
          </div>
        </div>

        {isLoading ? (
          <div style={{ padding: "64px 0", textAlign: "center" }}>
            <Spinner size={48} />
            <p className="bp6-text-muted" style={{ marginTop: 12 }}>
              Scanning and discovering installed plugins...
            </p>
          </div>
        ) : plugins.length === 0 ? (
          <NonIdealState
            icon="box"
            title="No Plugins Installed"
            description="No analytical plugins were found in the workspace plugins directory."
            action={
              <div style={{ display: "flex", gap: 8 }}>
                <Button
                  icon="cloud-upload"
                  intent={Intent.PRIMARY}
                  text="Install Plugin"
                  onClick={() => void handleInstallPlugin()}
                  loading={isInstalling}
                />
                <Button
                  icon="refresh"
                  text="Scan Again"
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
                  <h2>Installed Plugins ({filteredPlugins.length})</h2>
                  <p>Configured analytical capabilities available to the platform</p>
                </div>
                <div style={{ display: "flex", gap: 6, flexWrap: "wrap", flexShrink: 0 }}>
                  <Button
                    small
                    icon="tick-circle"
                    text="Enable All"
                    loading={isBulkToggling}
                    disabled={filteredIds.length === 0 || !hasDisabledInView}
                    onClick={() => void handleBulkToggle(filteredIds, true)}
                  />
                  <Button
                    small
                    icon="disable"
                    text="Disable All"
                    loading={isBulkToggling}
                    disabled={filteredIds.length === 0 || !hasEnabledInView}
                    onClick={() => void handleBulkToggle(filteredIds, false)}
                  />
                </div>
              </div>

              {filteredPlugins.length === 0 ? (
                <div style={{ padding: 32, textAlign: "center" }}>
                  <p className="bp6-text-muted">No plugins matched your filters.</p>
                </div>
              ) : (
                <div style={{ display: "flex", flexDirection: "column", gap: 8 }}>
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
                            title="Check runtime environment health"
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
                <p className="eyebrow">Plugin Details</p>
                <h2>{selectedPlugin.name}</h2>
                <p className="version">
                  v{selectedPlugin.version} ·{" "}
                  <span className={selectedPlugin.enabled ? "status-ready" : "status-disabled"}>
                    {selectedPlugin.enabled ? "Ready" : "Disabled"}
                  </span>
                </p>

                <div style={{ margin: "12px 0", display: "flex", gap: 6, flexWrap: "wrap" }}>
                  <Tag intent={selectedPlugin.enabled ? Intent.SUCCESS : Intent.NONE} multiline>
                    {selectedPlugin.enabled ? "Active" : "Disabled"}
                  </Tag>
                  <Tag intent={Intent.PRIMARY} multiline>
                    Runtime: {selectedPlugin.runtime_type}
                  </Tag>
                  <Tag multiline>Category: {selectedPlugin.category || "General"}</Tag>
                  <Tag multiline>Author: {selectedPlugin.author || "Platform"}</Tag>
                </div>

                <p className="details-copy">{selectedPlugin.description}</p>

                {selectedPlugin.tags.length > 0 && (
                  <div style={{ marginBottom: 16 }}>
                    <span
                      className="bp6-text-muted"
                      style={{ fontSize: "0.8em", display: "block", marginBottom: 4 }}
                    >
                      TAGS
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
                    title={`Healthcheck: ${healthResults[selectedPlugin.id].status.toUpperCase()}`}
                    style={{ marginBottom: 16 }}
                  >
                    {healthResults[selectedPlugin.id].error ||
                      "Runtime environment and dependencies verified."}
                  </Callout>
                )}

                {publishNotice && (
                  <Callout
                    intent={publishFailed ? Intent.WARNING : Intent.SUCCESS}
                    title={publishFailed ? "Map Explorer" : "Published to Map Explorer"}
                    style={{ marginBottom: 16 }}
                  >
                    {publishNotice}
                  </Callout>
                )}

                {lastResult && (
                  <PluginResultCard result={lastResult} onClear={() => setLastResult(null)} />
                )}

                <div className="details-action-row">
                  <Button
                    icon="play"
                    intent={Intent.SUCCESS}
                    text="Run Plugin"
                    style={{ flex: "1 1 140px" }}
                    disabled={!selectedPlugin.enabled}
                    onClick={() => handleOpenBatchDialog(selectedPlugin)}
                  />
                  <Button
                    icon="pulse"
                    text="Run Healthcheck"
                    style={{ flex: "1 1 140px" }}
                    loading={healthCheckingId === selectedPlugin.id}
                    onClick={() => void handleHealthCheck(selectedPlugin.id)}
                  />
                </div>
                <Button
                  intent={Intent.PRIMARY}
                  text="Inspect Contract & Schemas"
                  icon="document-share"
                  onClick={() => void handleInspectDetails(selectedPlugin.id)}
                  fill
                  style={{ marginTop: 8 }}
                />
                <Button
                  intent={Intent.NONE}
                  text="Configure Defaults"
                  icon="cog"
                  onClick={() => setConfigPluginId(selectedPlugin.id)}
                  fill
                  style={{ marginTop: 8 }}
                />

                {selectedPlugin.source === "user" && (
                  <Button
                    intent={Intent.DANGER}
                    icon="trash"
                    text="Uninstall Plugin"
                    onClick={() => setIsConfirmRemoveOpen(true)}
                    loading={isRemoving}
                    fill
                    style={{ marginTop: 8 }}
                  />
                )}
              </aside>
            )}
          </section>
        )}

        {/* Unified Batch & Single-Image Run Dialog */}
        {isBatchDialogOpen && (
          <PluginBatchRunDialog
            isOpen
            enabledPlugins={enabledPlugins}
            focusPlugin={batchFocusPlugin}
            onClose={() => {
              setIsBatchDialogOpen(false);
              setBatchFocusPlugin(null);
            }}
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

        {/* Confirm Remove Alert Dialog */}
        <Alert
          isOpen={isConfirmRemoveOpen}
          cancelButtonText="Cancel"
          confirmButtonText="Uninstall Plugin"
          intent={Intent.DANGER}
          icon="trash"
          onCancel={() => setIsConfirmRemoveOpen(false)}
          onConfirm={() => {
            void handleConfirmRemove();
          }}
        >
          <p>
            Are you sure you want to permanently uninstall <strong>{selectedPlugin?.name}</strong>?
            This action will remove the plugin package and its configuration.
          </p>
        </Alert>
      </section>
    </main>
  );
}
