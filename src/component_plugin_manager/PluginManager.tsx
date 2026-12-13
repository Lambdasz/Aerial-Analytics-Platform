import { useEffect, useState, useMemo, useCallback } from "react";
import { invoke } from "@tauri-apps/api/core";
import {
  Alert,
  Button,
  Card,
  Elevation,
  HTMLSelect,
  InputGroup,
  NonIdealState,
  Spinner,
  Switch,
  Tag,
  Intent,
  Callout,
  Dialog,
} from "@blueprintjs/core";
import { open } from "@tauri-apps/plugin-dialog";
import { useI18n } from "../lib/i18n";
import { Rich } from "../lib/i18n/Rich";
import { listProjects, type Project } from "../modules/module-01/projectCommands";
import {
  getSessionsByProject,
  getImagesBySession,
  commandErrorMessage,
  type Session,
  type StoredImage,
} from "../modules/module-01/sessionCommands";
import {
  getInstalledPlugins,
  reloadPlugins,
  setPluginStatus,
  checkPluginHealth,
  getPluginDetails,
  installPlugin,
  removePlugin,
  formatErrorMessage,
} from "./pluginCommands";
import { PluginExecutionModal, type PluginExecutionTarget } from "./PluginExecutionModal";
import { PluginContractModal } from "./PluginContractModal";
import { PluginConfigModal } from "./PluginConfigModal";
import { PluginAssetsPanel } from "./PluginAssetsPanel";
import { PluginResultCard } from "./PluginResultCard";
import type {
  PluginSummary,
  HealthStatusDto,
  PluginDetailsDto,
  StandardJobResult,
} from "../types/plugin";
import { isTurned, makePhotoFrame, photoFrameArgs } from "../modules/module-03/lib/photoFootprint";
import "./PluginManager.css";

export function PluginManager() {
  const { t, formatTime } = useI18n();
  const [plugins, setPlugins] = useState<PluginSummary[]>([]);
  const [isLoading, setIsLoading] = useState<boolean>(true);
  const [isInstalling, setIsInstalling] = useState<boolean>(false);
  const [isRemoving, setIsRemoving] = useState<boolean>(false);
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

  // Run target picker (project -> session -> image, straight from the app DB)
  const [pendingPluginId, setPendingPluginId] = useState<string | null>(null);
  const [isTargetOpen, setIsTargetOpen] = useState(false);
  const [isLoadingTargets, setIsLoadingTargets] = useState(false);
  const [projects, setProjects] = useState<Project[]>([]);
  const [sessions, setSessions] = useState<Session[]>([]);
  const [images, setImages] = useState<StoredImage[]>([]);
  const [selProject, setSelProject] = useState("");
  const [selSession, setSelSession] = useState("");
  const [selImage, setSelImage] = useState("");
  const [imageFilter, setImageFilter] = useState("");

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

  // 5. Run plugin: pick project -> session -> image recorded by Module 1
  const handleRunPlugin = async (pluginId: string) => {
    setErrorNotice(null);
    setPendingPluginId(pluginId);
    setSelImage("");
    setImageFilter("");
    setIsTargetOpen(true);
    if (projects.length > 0) return;
    setIsLoadingTargets(true);
    try {
      const data = await listProjects();
      setProjects(data);
      if (data.length > 0) {
        setSelProject((prev) => prev || data[0].id);
        const loaded = await getSessionsByProject(data[0].id);
        setSessions(loaded);
        if (loaded.length > 0) {
          setSelSession(loaded[0].id);
          setImages(await getImagesBySession(loaded[0].id));
        }
      }
    } catch (err) {
      setErrorNotice(commandErrorMessage(err));
    } finally {
      setIsLoadingTargets(false);
    }
  };

  const handleSelectProject = async (projectId: string) => {
    setSelProject(projectId);
    setSelSession("");
    setSessions([]);
    setImages([]);
    setSelImage("");
    setIsLoadingTargets(true);
    try {
      const loaded = await getSessionsByProject(projectId);
      setSessions(loaded);
      if (loaded.length > 0) {
        setSelSession(loaded[0].id);
        setImages(await getImagesBySession(loaded[0].id));
      }
    } catch (err) {
      setErrorNotice(commandErrorMessage(err));
    } finally {
      setIsLoadingTargets(false);
    }
  };

  const handleSelectSession = async (sessionId: string) => {
    setSelSession(sessionId);
    setImages([]);
    setSelImage("");
    setIsLoadingTargets(true);
    try {
      setImages(await getImagesBySession(sessionId));
    } catch (err) {
      setErrorNotice(commandErrorMessage(err));
    } finally {
      setIsLoadingTargets(false);
    }
  };

  const handleConfirmTarget = () => {
    const image = images.find((item) => item.id === selImage);
    if (!image || !pendingPluginId) return;
    const format = (image.format ?? "").toLowerCase();
    const extension = image.filePath.split(/[/\\]/).pop()?.split(".").pop()?.toLowerCase() ?? "";
    const mimeType =
      format === "png" || extension === "png"
        ? "image/png"
        : format === "tiff" || extension === "tif" || extension === "tiff"
          ? "image/tiff"
          : "image/jpeg";
    setLastResult(null);
    setExecPluginId(pendingPluginId);
    // Plugins place a whole photo on a north-up box around its GPS point; a
    // photo turned by its heading has that output turned back on publish.
    const frame = makePhotoFrame(image.locationLon, image.locationLat, image.headingDeg);
    setExecTarget({
      imagePath: image.filePath,
      imageId: image.id,
      mimeType,
      sessionId: image.sessionId,
      photoFrame: isTurned(frame) ? frame : undefined,
    });
    setIsTargetOpen(false);
  };

  const filteredImages = useMemo(() => {
    const query = imageFilter.trim().toLowerCase();
    if (!query) return images;
    return images.filter((image) => image.filePath.toLowerCase().includes(query));
  }, [images, imageFilter]);

  /**
   * Pushes a finished run into Module 3 storage. The backend saves the
   * GeoJSON artifact as a spatial result and emits `spatial_result:saved`,
   * which Map Explorer listens to, so the layer appears without a reload.
   */
  const publishRun = async (result: StandardJobResult, pluginName: string) => {
    setPublishNotice(null);
    setPublishFailed(false);
    try {
      const saved = await invoke<Array<{ layer_name: string }>>("publish_plugin_run", {
        result,
        layerName: `${pluginName} · ${formatTime(new Date(), { hour: "2-digit", minute: "2-digit", second: "2-digit" })}`,
        imageId: execTarget?.imageId ?? null,
        sessionId: execTarget?.sessionId ?? null,
        pluginId: execPluginId,
        photoFrame: photoFrameArgs(execTarget?.photoFrame),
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
  const categories = useMemo(() => {
    const set = new Set<string>();
    plugins.forEach((p) => {
      if (p.category) set.add(p.category);
    });
    return Array.from(set);
  }, [plugins]);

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

  const enabledCount = plugins.filter((p) => p.enabled).length;

  return (
    <main className="plugin-shell">
      <section className="plugin-content">
        <header className="topbar">
          <div>
            <p className="eyebrow">{t("plugins.page.eyebrow")}</p>
            <h1>{t("plugins.page.title")}</h1>
          </div>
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
              text={t("plugins.action.reload")}
              onClick={() => void loadPlugins(undefined, true)}
              loading={isLoading}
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
                alignItems: "center",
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
                alignItems: "center",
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
                <div>
                  <h2>{t("plugins.list.title", { count: filteredPlugins.length })}</h2>
                  <p>{t("plugins.list.subtitle")}</p>
                </div>
              </div>

              {filteredPlugins.length === 0 ? (
                <div style={{ padding: 32, textAlign: "center" }}>
                  <p className="bp6-text-muted">{t("plugins.list.noMatch")}</p>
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
                        interactive
                        elevation={isSelected ? Elevation.TWO : Elevation.ZERO}
                        style={{
                          display: "flex",
                          alignItems: "center",
                          justifyContent: "space-between",
                          gap: 12,
                          padding: "12px 16px",
                          borderLeft: isSelected
                            ? "4px solid var(--color-apple-blue, #0066cc)"
                            : "4px solid transparent",
                          backgroundColor: isSelected ? "rgba(19, 124, 189, 0.05)" : undefined,
                        }}
                        onClick={() => setSelectedPluginId(plugin.id)}
                      >
                        <div
                          style={{
                            display: "flex",
                            flexDirection: "column",
                            gap: 4,
                            flex: 1,
                            minWidth: 0,
                          }}
                        >
                          <div
                            style={{
                              display: "flex",
                              alignItems: "center",
                              flexWrap: "wrap",
                              gap: 8,
                              minWidth: 0,
                            }}
                          >
                            <strong style={{ fontSize: "1.05em", overflowWrap: "anywhere" }}>
                              {plugin.name}
                            </strong>
                            <Tag minimal round>
                              v{plugin.version}
                            </Tag>
                            <Tag minimal intent={isHealthy ? Intent.SUCCESS : Intent.WARNING}>
                              {plugin.runtime_type}
                            </Tag>
                            {plugin.category && (
                              <Tag minimal intent={Intent.PRIMARY}>
                                {plugin.category}
                              </Tag>
                            )}
                          </div>
                          <p
                            className="bp6-text-muted"
                            style={{
                              margin: 0,
                              fontSize: "0.88em",
                              overflow: "hidden",
                              textOverflow: "ellipsis",
                              whiteSpace: "nowrap",
                            }}
                          >
                            {plugin.description}
                          </p>
                        </div>

                        <div
                          style={{ display: "flex", alignItems: "center", gap: 16, flexShrink: 0 }}
                        >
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
                  <Tag intent={selectedPlugin.enabled ? Intent.SUCCESS : Intent.NONE}>
                    {selectedPlugin.enabled
                      ? t("plugins.status.active")
                      : t("plugins.status.disabled")}
                  </Tag>
                  <Tag intent={Intent.PRIMARY}>
                    {t("plugins.details.runtime", { value: selectedPlugin.runtime_type })}
                  </Tag>
                  <Tag>
                    {t("plugins.details.category", {
                      value: selectedPlugin.category || t("plugins.details.general"),
                    })}
                  </Tag>
                  <Tag>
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
                        <Tag key={tag} minimal round>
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

                <div className="details-primary-actions">
                  <Button
                    icon="play"
                    intent={Intent.SUCCESS}
                    text={t("plugins.action.run")}
                    disabled={!selectedPlugin.enabled}
                    onClick={() => void handleRunPlugin(selectedPlugin.id)}
                  />
                  <Button
                    icon="pulse"
                    text={t("plugins.action.healthcheck")}
                    loading={healthCheckingId === selectedPlugin.id}
                    onClick={() => void handleHealthCheck(selectedPlugin.id)}
                  />
                </div>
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

                {selectedPlugin.source === "user" && (
                  <Button
                    intent={Intent.DANGER}
                    icon="trash"
                    text={t("plugins.action.uninstall")}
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

        {/* Run target picker: project -> session -> image from the app database */}
        <Dialog
          isOpen={isTargetOpen}
          onClose={() => setIsTargetOpen(false)}
          title={t("plugins.target.title", {
            name: plugins.find((p) => p.id === pendingPluginId)?.name ?? "Plugin",
          })}
          className="plugin-manager-dialog"
          style={{ width: 560, maxWidth: "95vw" }}
        >
          <div className="bp6-dialog-body" style={{ maxHeight: 560, overflowY: "auto" }}>
            {isLoadingTargets ? (
              <div style={{ textAlign: "center", padding: "24px 0" }}>
                <Spinner size={28} />
              </div>
            ) : (
              <>
                <div className="bp6-label">{t("plugins.target.project")}</div>
                <HTMLSelect
                  fill
                  value={selProject}
                  placeholder={t("plugins.target.selectProject")}
                  onChange={(e) => void handleSelectProject(e.currentTarget.value)}
                  options={projects.map((project) => ({
                    label: project.name,
                    value: project.id,
                  }))}
                />

                <div className="bp6-label" style={{ marginTop: 12 }}>
                  {t("plugins.target.session")}
                </div>
                <HTMLSelect
                  fill
                  value={selSession}
                  placeholder={t("plugins.target.selectSession")}
                  disabled={sessions.length === 0}
                  onChange={(e) => void handleSelectSession(e.currentTarget.value)}
                  options={sessions.map((session) => ({
                    label: `${session.name} (${session.dateStart?.slice(0, 10) || t("plugins.target.noDate")})`,
                    value: session.id,
                  }))}
                />

                <div className="bp6-label" style={{ marginTop: 12 }}>
                  {t("plugins.target.image", { count: images.length })}
                </div>
                <InputGroup
                  small
                  fill
                  leftIcon="search"
                  placeholder={t("plugins.target.filterPlaceholder")}
                  value={imageFilter}
                  onChange={(e) => setImageFilter(e.target.value)}
                />
                <div
                  style={{
                    maxHeight: 240,
                    overflowY: "auto",
                    border: "1px solid var(--color-hairline-silver, #d6d6d6)",
                    borderRadius: 4,
                    marginTop: 6,
                  }}
                >
                  {filteredImages.length === 0 ? (
                    <div className="bp6-text-muted" style={{ padding: 12, fontSize: "0.85em" }}>
                      {images.length === 0
                        ? t("plugins.target.noImages")
                        : t("plugins.target.noImageMatch")}
                    </div>
                  ) : (
                    filteredImages.map((image) => (
                      <div
                        key={image.id}
                        role="button"
                        tabIndex={0}
                        onClick={() => setSelImage(image.id)}
                        onKeyDown={(e) => {
                          if (e.key === "Enter" || e.key === " ") {
                            e.preventDefault();
                            setSelImage(image.id);
                          }
                        }}
                        style={{
                          display: "flex",
                          justifyContent: "space-between",
                          gap: 8,
                          padding: "6px 10px",
                          fontSize: "0.8em",
                          cursor: "pointer",
                          background:
                            selImage === image.id ? "rgba(19, 124, 189, 0.12)" : "transparent",
                        }}
                      >
                        <span
                          style={{
                            minWidth: 0,
                            flex: 1,
                            overflow: "hidden",
                            textOverflow: "ellipsis",
                            whiteSpace: "nowrap",
                          }}
                        >
                          {image.filePath.split(/[/\\]/).pop()}
                        </span>
                        <span className="bp6-text-muted" style={{ flexShrink: 0 }}>
                          {image.analysisReady === false ? t("plugins.target.notReady") : ""}
                        </span>
                      </div>
                    ))
                  )}
                </div>
              </>
            )}
          </div>
          <div className="bp6-dialog-footer">
            <div className="bp6-dialog-footer-actions">
              <Button text={t("common.cancel")} onClick={() => setIsTargetOpen(false)} />
              <Button
                intent={Intent.SUCCESS}
                icon="play"
                text={t("plugins.target.run")}
                disabled={!selImage}
                onClick={handleConfirmTarget}
              />
            </div>
          </div>
        </Dialog>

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
              const pluginName =
                plugins.find((plugin) => plugin.id === execPluginId)?.name ?? "Plugin";
              setLastResult(result);
              setExecTarget(null);
              setExecPluginId(null);
              void publishRun(result, pluginName);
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
