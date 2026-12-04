import React, { useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { HTMLSelect, Icon, Spinner } from "@blueprintjs/core";
import { isTauri } from "@tauri-apps/api/core";
import {
  formatErrorMessage,
  queryCompatiblePlugins,
} from "../../../component_plugin_manager/pluginCommands";
import type { PluginSummary } from "../../../types/plugin";
import { toTargetDescriptor, type AoiMatchedImagery } from "../lib/aoiImageryMatcher";
import { formatArea } from "../lib/geoJson";
import type { AoiFeature } from "../types/aoi";
import type { AoiContextMenuRequest } from "./SavedAoiLayer";
import "../styles/AoiContextMenu.css";

export interface AoiContextMenuProps {
  request: AoiContextMenuRequest | null;
  onClose: () => void;
  onSelectPlugin: (aoi: AoiFeature, imagery: AoiMatchedImagery, plugin: PluginSummary) => void;
  onFocusAoi?: (aoi: AoiFeature) => void;
  onOpenAoiTab?: () => void;
}

const RUNTIME_LABELS: Record<string, string> = {
  binary: "Rust",
  python: "Python",
  wasm: "WASM",
};

const MENU_MARGIN = 12;

export const AoiContextMenu: React.FC<AoiContextMenuProps> = ({
  request,
  onClose,
  onSelectPlugin,
  onFocusAoi,
  onOpenAoiTab,
}) => {
  const menuRef = useRef<HTMLDivElement>(null);
  const [prevRequest, setPrevRequest] = useState<AoiContextMenuRequest | null>(request);
  const [selectedImageryId, setSelectedImageryId] = useState<string>(
    () => request?.matchedImagery[0]?.id ?? "",
  );
  if (prevRequest !== request) {
    setPrevRequest(request);
    setSelectedImageryId(request?.matchedImagery[0]?.id ?? "");
  }

  const [queryState, setQueryState] = useState<{
    key: string;
    plugins: PluginSummary[];
    error: string | null;
  }>({ key: "", plugins: [], error: null });
  const [position, setPosition] = useState<{ left: number; top: number }>({ left: 0, top: 0 });

  const selectedImagery: AoiMatchedImagery | null = useMemo(() => {
    if (!request || request.matchedImagery.length === 0) return null;
    return (
      request.matchedImagery.find((item) => item.id === selectedImageryId) ??
      request.matchedImagery[0]
    );
  }, [request, selectedImageryId]);

  const queryKey = useMemo(() => {
    if (!request || !selectedImagery) return "";
    return `${request.aoi.properties.aoi_id}:${selectedImagery.kind}:${selectedImagery.id}`;
  }, [request, selectedImagery]);

  const tauriAvailable = isTauri();
  const isLoadingPlugins = Boolean(queryKey && tauriAvailable && queryState.key !== queryKey);
  const plugins = queryState.key === queryKey ? queryState.plugins : [];
  const pluginError =
    queryKey && !tauriAvailable
      ? "Plugin Registry hanya tersedia pada aplikasi desktop Tauri."
      : queryState.key === queryKey
        ? queryState.error
        : null;

  // Query daftar plugin kompatibel dari Plugin Registry Modul 02 setiap kali target berubah
  useEffect(() => {
    if (!queryKey || !selectedImagery || !tauriAvailable) {
      return;
    }

    let cancelled = false;
    const descriptor = toTargetDescriptor(selectedImagery);
    queryCompatiblePlugins(descriptor)
      .then((list) => {
        if (cancelled) return;
        const sorted = [...list].sort((a, b) => a.name.localeCompare(b.name));
        setQueryState({ key: queryKey, plugins: sorted, error: null });
      })
      .catch((err) => {
        if (cancelled) return;
        setQueryState({ key: queryKey, plugins: [], error: formatErrorMessage(err) });
      });

    return () => {
      cancelled = true;
    };
  }, [queryKey, selectedImagery, tauriAvailable]);

  // Clamp posisi popup agar tidak terpotong tepi layar
  useLayoutEffect(() => {
    if (!request) return;
    const el = menuRef.current;
    const width = el?.offsetWidth || 320;
    const height = el?.offsetHeight || 360;
    const maxLeft = Math.max(MENU_MARGIN, window.innerWidth - width - MENU_MARGIN);
    const maxTop = Math.max(MENU_MARGIN, window.innerHeight - height - MENU_MARGIN);
    setPosition({
      left: Math.min(Math.max(MENU_MARGIN, request.clientX), maxLeft),
      top: Math.min(Math.max(MENU_MARGIN, request.clientY), maxTop),
    });
  }, [request, plugins.length, isLoadingPlugins]);

  // Tutup popup saat klik di luar atau tekan Escape
  useEffect(() => {
    if (!request) return;

    const handleMouseDown = (ev: MouseEvent) => {
      const target = ev.target as Node | null;
      if (menuRef.current && target && !menuRef.current.contains(target)) {
        onClose();
      }
    };
    const handleKeyDown = (ev: KeyboardEvent) => {
      if (ev.key === "Escape") {
        onClose();
      }
    };

    window.addEventListener("mousedown", handleMouseDown, true);
    window.addEventListener("keydown", handleKeyDown);
    return () => {
      window.removeEventListener("mousedown", handleMouseDown, true);
      window.removeEventListener("keydown", handleKeyDown);
    };
  }, [request, onClose]);

  if (!request) return null;

  const { aoi, matchedImagery } = request;
  const orthoCount = matchedImagery.filter((m) => m.kind === "orthomosaic").length;
  const photoCount = matchedImagery.filter((m) => m.kind === "session_photo").length;
  const imagerySummaryParts: string[] = [];
  if (orthoCount > 0) imagerySummaryParts.push(`${orthoCount} Ortho`);
  if (photoCount > 0) imagerySummaryParts.push(`${photoCount} Foto`);
  const imagerySummary =
    imagerySummaryParts.length > 0 ? imagerySummaryParts.join(" · ") : "Tanpa Foto";

  return (
    <div
      ref={menuRef}
      role="menu"
      tabIndex={-1}
      aria-label={`Opsi analisis untuk AOI ${aoi.properties.name}`}
      className="aoi-context-menu"
      style={{ left: position.left, top: position.top }}
      onContextMenu={(ev) => ev.preventDefault()}
    >
      {/* Header AOI */}
      <div className="aoi-context-menu__header">
        <div className="aoi-context-menu__badge-row">
          <span className="aoi-context-menu__badge">
            <Icon icon="polygon-filter" size={10} />
            AOI · {aoi.properties.aoi_type || "Umum"}
          </span>
          <span className="aoi-context-menu__meta-pill">{imagerySummary}</span>
        </div>
        <div className="aoi-context-menu__title" title={aoi.properties.name}>
          {aoi.properties.name || "Area of Interest"}
        </div>
        <div className="aoi-context-menu__subtitle">
          <span>Luas: {formatArea(aoi.properties.calculated_area_sq_m)}</span>
          <span>•</span>
          <span style={{ fontFamily: "monospace", fontSize: 10.5 }}>{aoi.properties.aoi_id}</span>
        </div>
      </div>

      {/* Konten Utama: Target Citra + Daftar Plugin */}
      {matchedImagery.length === 0 ? (
        <div className="aoi-context-menu__section">
          <div className="aoi-context-menu__empty">
            <Icon icon="media" size={18} color="#94a3b8" style={{ marginBottom: 6 }} />
            <div style={{ fontWeight: 600, color: "#334155" }}>Tidak ada foto di dalam AOI ini</div>
            <div style={{ marginTop: 3, fontSize: 11 }}>
              Pastikan sesi foto penerbangan atau citra orthomosaic mencakup area AOI dan tidak
              disembunyikan di panel Layers.
            </div>
          </div>
        </div>
      ) : (
        <>
          {/* Sumber Citra Target */}
          <div className="aoi-context-menu__section">
            <div className="aoi-context-menu__section-label">
              <span>Sumber Citra Target</span>
              {selectedImagery && (
                <span>~{Math.round(selectedImagery.overlapRatio * 100)}% cakupan</span>
              )}
            </div>

            {matchedImagery.length === 1 && selectedImagery ? (
              <div className="aoi-context-menu__imagery-pill">
                <span className="aoi-context-menu__imagery-name" title={selectedImagery.label}>
                  {selectedImagery.label}
                </span>
                <span
                  className={`aoi-context-menu__imagery-tag${
                    selectedImagery.kind === "orthomosaic"
                      ? " aoi-context-menu__imagery-tag--ortho"
                      : ""
                  }`}
                >
                  {selectedImagery.kind === "orthomosaic" ? "Ortho" : "Foto Sesi"}
                </span>
              </div>
            ) : (
              <HTMLSelect
                fill
                value={selectedImagery?.id ?? ""}
                onChange={(ev) => setSelectedImageryId(ev.currentTarget.value)}
                options={matchedImagery.map((item) => ({
                  value: item.id,
                  label: `[${item.kind === "orthomosaic" ? "Ortho" : "Foto"}] ${item.label} (${Math.round(
                    item.overlapRatio * 100,
                  )}%)`,
                }))}
              />
            )}
          </div>

          {/* Daftar Plugin Analitik */}
          <div style={{ padding: "8px 14px 2px" }}>
            <div className="aoi-context-menu__section-label" style={{ marginBottom: 2 }}>
              <span>Jalankan Plugin Analisis</span>
              {!isLoadingPlugins && <span>{plugins.length} tersedia</span>}
            </div>
          </div>

          <div className="aoi-context-menu__plugins">
            {isLoadingPlugins && (
              <div className="aoi-context-menu__empty">
                <Spinner size={18} />
                <div style={{ marginTop: 6 }}>Memuat plugin yang kompatibel...</div>
              </div>
            )}

            {!isLoadingPlugins && pluginError && (
              <div className="aoi-context-menu__empty" style={{ color: "#b91c1c" }}>
                {pluginError}
              </div>
            )}

            {!isLoadingPlugins && !pluginError && plugins.length === 0 && (
              <div className="aoi-context-menu__empty">
                Belum ada plugin aktif yang kompatibel dengan citra ini. Aktifkan plugin di halaman{" "}
                <strong>Plugin Manager</strong>.
              </div>
            )}

            {!isLoadingPlugins &&
              !pluginError &&
              selectedImagery &&
              plugins.map((plugin) => (
                <button
                  key={plugin.id}
                  type="button"
                  role="menuitem"
                  className="aoi-context-menu__plugin-btn"
                  onClick={() => onSelectPlugin(aoi, selectedImagery, plugin)}
                >
                  <div className="aoi-context-menu__plugin-top">
                    <span className="aoi-context-menu__plugin-name" title={plugin.name}>
                      {plugin.name}
                    </span>
                    <span className="aoi-context-menu__plugin-badges">
                      {plugin.health_status === "unhealthy" && (
                        <span
                          className="aoi-context-menu__health-warn"
                          title="Healthcheck plugin bermasalah — periksa dependensi di Plugin Manager"
                        >
                          Perlu Cek
                        </span>
                      )}
                      <span className="aoi-context-menu__runtime-badge">
                        {RUNTIME_LABELS[plugin.runtime_type] ?? plugin.runtime_type}
                      </span>
                    </span>
                  </div>
                  <div className="aoi-context-menu__plugin-desc">{plugin.description}</div>
                </button>
              ))}
          </div>
        </>
      )}

      {/* Aksi Pendukung AOI */}
      <div className="aoi-context-menu__footer">
        {onFocusAoi && (
          <button
            type="button"
            className="aoi-context-menu__footer-btn"
            onClick={() => {
              onFocusAoi(aoi);
              onClose();
            }}
          >
            <Icon icon="locate" size={12} />
            <span>Fokus AOI</span>
          </button>
        )}
        {onOpenAoiTab && (
          <button
            type="button"
            className="aoi-context-menu__footer-btn"
            onClick={() => {
              onOpenAoiTab();
              onClose();
            }}
          >
            <Icon icon="layers" size={12} />
            <span>Panel AOI</span>
          </button>
        )}
      </div>
    </div>
  );
};
