import { useEffect, useMemo, useRef, useState } from "react";
import * as L from "leaflet";
import { MapContainer, TileLayer, useMap } from "react-leaflet";
import {
  Button,
  ButtonGroup,
  Callout,
  HTMLSelect,
  HTMLTable,
  Intent,
  NonIdealState,
  Spinner,
  Tag,
} from "@blueprintjs/core";

import "../module-03/leaflet-setup";
import { BASEMAPS, type BasemapKey, DEFAULT_MAP_VIEW } from "../module-03/config/mapConfig";
import { loadImagePreview, loadImageThumbnail } from "../../lib/imagePreview";
import { commandErrorMessage, type Session } from "../module-01/sessionCommands";
import {
  type ComparisonRecord,
  type GeoJsonFeatureCollection,
  type ImageObservation,
  type MagnitudeDirection,
  type MagnitudeLevel,
  type ObservationSkipReason,
  type SessionComparisonReport,
  type SpatialChangeReport,
  type SpatialComparability,
  type TimelineStepSummary,
  type TreeCountDirection,
  compareProjectTimeline,
  compareSessions,
  detectChangeAreas,
  exportComparisonJson,
  getChangeSummary,
} from "./module10Commands";

function fileName(path: string): string {
  const parts = path.split(/[\\/]/);
  return parts[parts.length - 1] || path;
}

function openPlatformModule(moduleId: string): void {
  window.dispatchEvent(new CustomEvent("open-module", { detail: { moduleId } }));
}

const LEVEL_INTENT: Record<MagnitudeLevel, Intent> = {
  rendah: Intent.SUCCESS,
  sedang: Intent.WARNING,
  tinggi: Intent.DANGER,
};

const LEVEL_LABEL: Record<MagnitudeLevel, string> = {
  rendah: "Low",
  sedang: "Medium",
  tinggi: "High",
};

const DIRECTION_LABEL: Record<MagnitudeDirection, string> = {
  meningkat: "Increase",
  menurun: "Decrease",
  tetap: "Stable",
};

const TREE_DIRECTION_LABEL: Record<TreeCountDirection, string> = {
  bertambah: "Gain",
  berkurang: "Loss",
  tetap: "Unchanged",
};

function formatSignedPp(value: number, digits = 2): string {
  const prefix = value > 0 ? "+" : "";
  return `${prefix}${value.toFixed(digits)} pp`;
}

function formatDateLabel(isoOrDate: string): string {
  const raw = isoOrDate.slice(0, 10);
  const parsed = new Date(`${raw}T00:00:00`);
  if (Number.isNaN(parsed.getTime())) return raw;
  return parsed.toLocaleDateString("en-US", {
    day: "numeric",
    month: "short",
    year: "numeric",
  });
}

function formatCaptureMeta(obs: ImageObservation): string {
  const parts: string[] = [];
  if (obs.capturedAt.length >= 16) {
    parts.push(obs.capturedAt.slice(11, 16));
  }
  if (obs.latitude !== null && obs.longitude !== null) {
    parts.push(`${obs.latitude.toFixed(5)}, ${obs.longitude.toFixed(5)}`);
  }
  if (obs.altitudeM !== null) {
    parts.push(`${obs.altitudeM.toFixed(0)} m`);
  }
  if (obs.width !== null && obs.height !== null) {
    parts.push(`${obs.width}×${obs.height}`);
  }
  return parts.join(" · ") || "Metadata recorded";
}

function formatSourceBadge(source: string): string {
  if (source.startsWith("plugin:")) {
    return "Vegetation Plugin";
  }
  if (source.startsWith("indicator:")) {
    return "Plot Indicator";
  }
  return "ExG Canopy Index";
}

function skipReasonText(reason: ObservationSkipReason): string {
  return reason === "missing_capture_time"
    ? "missing EXIF capture timestamp"
    : "marked not ready for analysis";
}

/** Loads a high-res preview (revoking its blob URL on unmount) with thumbnail fallback. */
function useAerialFrameUrl(filePath: string): { url: string | null; failed: boolean } {
  const [state, setState] = useState<{
    path: string;
    url: string | null;
    failed: boolean;
  }>({ path: "", url: null, failed: false });

  useEffect(() => {
    if (!filePath) return;
    let cancelled = false;
    let ownedObjectUrl: string | null = null;

    loadImagePreview(filePath)
      .then((previewUrl) => {
        if (cancelled) {
          URL.revokeObjectURL(previewUrl);
          return;
        }
        ownedObjectUrl = previewUrl;
        setState({ path: filePath, url: previewUrl, failed: false });
      })
      .catch(() =>
        loadImageThumbnail(filePath)
          .then((thumbUrl) => {
            if (!cancelled) {
              setState({ path: filePath, url: thumbUrl, failed: false });
            }
          })
          .catch(() => {
            if (!cancelled) {
              setState({ path: filePath, url: null, failed: true });
            }
          }),
      );

    return () => {
      cancelled = true;
      if (ownedObjectUrl) {
        URL.revokeObjectURL(ownedObjectUrl);
      }
    };
  }, [filePath]);

  if (state.path !== filePath) {
    return { url: null, failed: false };
  }
  return { url: state.url, failed: state.failed };
}

/** Interactive Before / After visual viewer with Split Curtain and Side-by-Side modes. */
function VisualComparisonViewer({
  before,
  after,
  beforeCoveragePercent,
  afterCoveragePercent,
}: {
  before: ImageObservation;
  after: ImageObservation;
  beforeCoveragePercent: number;
  afterCoveragePercent: number;
}) {
  const [mode, setMode] = useState<"split" | "side">("split");
  const [splitPercent, setSplitPercent] = useState(50);
  const beforeFrame = useAerialFrameUrl(before.filePath);
  const afterFrame = useAerialFrameUrl(after.filePath);

  return (
    <div className="m10-viewer">
      <div className="m10-viewer__toolbar">
        <div>
          <h3 className="m10-section-title">Before &amp; After Visual Inspection</h3>
          <p className="m10-section-subtitle">
            Compare representative aerial frames from the selected baseline and target periods.
          </p>
        </div>
        <ButtonGroup minimal className="m10-viewer__mode-group">
          <Button
            small
            active={mode === "split"}
            icon="comparison"
            text="Split Slider"
            onClick={() => setMode("split")}
          />
          <Button
            small
            active={mode === "side"}
            icon="column-layout"
            text="Side by Side"
            onClick={() => setMode("side")}
          />
        </ButtonGroup>
      </div>

      {mode === "split" ? (
        <div className="m10-split-stage">
          <div className="m10-split-canvas">
            <div className="m10-split-layer">
              {afterFrame.url ? (
                <img
                  src={afterFrame.url}
                  alt="Target period aerial capture"
                  className="m10-split-img"
                />
              ) : afterFrame.failed ? (
                <div className="m10-frame-placeholder">Target preview unavailable</div>
              ) : (
                <div className="m10-frame-placeholder">
                  <Spinner size={22} />
                </div>
              )}
            </div>

            <div
              className="m10-split-layer m10-split-layer--before"
              style={{ clipPath: `inset(0 ${100 - splitPercent}% 0 0)` }}
            >
              {beforeFrame.url ? (
                <img
                  src={beforeFrame.url}
                  alt="Baseline period aerial capture"
                  className="m10-split-img"
                />
              ) : beforeFrame.failed ? (
                <div className="m10-frame-placeholder">Baseline preview unavailable</div>
              ) : (
                <div className="m10-frame-placeholder">
                  <Spinner size={22} />
                </div>
              )}
            </div>

            <div className="m10-split-divider" style={{ left: `${splitPercent}%` }} />

            <span className="m10-split-pill m10-split-pill--before">
              Before · {formatDateLabel(before.capturedAt)} ({beforeCoveragePercent.toFixed(1)}%)
            </span>
            <span className="m10-split-pill m10-split-pill--after">
              After · {formatDateLabel(after.capturedAt)} ({afterCoveragePercent.toFixed(1)}%)
            </span>
          </div>

          <div className="m10-split-slider-row">
            <span className="m10-split-slider-label">Before</span>
            <input
              type="range"
              aria-label="Before and After split position"
              min={0}
              max={100}
              value={splitPercent}
              onChange={(event) => setSplitPercent(Number(event.currentTarget.value))}
              className="m10-split-range"
            />
            <span className="m10-split-slider-label">After</span>
          </div>
        </div>
      ) : (
        <div className="m10-side-grid">
          {[
            {
              tag: "Before (Baseline)",
              obs: before,
              frame: beforeFrame,
              coverage: beforeCoveragePercent,
              alt: "Baseline period aerial capture",
            },
            {
              tag: "After (Target)",
              obs: after,
              frame: afterFrame,
              coverage: afterCoveragePercent,
              alt: "Target period aerial capture",
            },
          ].map((item) => (
            <figure key={item.tag} className="m10-frame-card">
              <div className="m10-frame-card__head">
                <span className="m10-frame-card__role">{item.tag}</span>
                <Tag minimal round intent={Intent.PRIMARY}>
                  {item.coverage.toFixed(1)}% canopy
                </Tag>
              </div>
              <div className="m10-frame-card__viewport">
                {item.frame.url ? (
                  <img src={item.frame.url} alt={item.alt} className="m10-frame-card__img" />
                ) : item.frame.failed ? (
                  <span className="m10-frame-placeholder">Preview unavailable</span>
                ) : (
                  <Spinner size={20} />
                )}
              </div>
              <figcaption className="m10-frame-card__caption">
                <strong>{formatDateLabel(item.obs.capturedAt)}</strong> ·{" "}
                <span title={item.obs.filePath}>{fileName(item.obs.filePath)}</span>
                <div className="m10-frame-card__meta">{formatCaptureMeta(item.obs)}</div>
              </figcaption>
            </figure>
          ))}
        </div>
      )}

      {mode === "split" && (
        <div className="m10-meta-strip">
          <div className="m10-meta-strip__item">
            <span className="m10-meta-strip__label">Baseline Frame</span>
            <strong title={before.filePath}>{fileName(before.filePath)}</strong>
            <span>{formatCaptureMeta(before)}</span>
          </div>
          <div className="m10-meta-strip__item">
            <span className="m10-meta-strip__label">Target Frame</span>
            <strong title={after.filePath}>{fileName(after.filePath)}</strong>
            <span>{formatCaptureMeta(after)}</span>
          </div>
        </div>
      )}
    </div>
  );
}

/** Estimates a ground bounding box for an aerial frame from GPS, altitude, and pixel size. */
function estimateObservationBounds(
  obs: ImageObservation | null,
): [[number, number], [number, number]] | null {
  if (
    !obs ||
    obs.latitude === null ||
    obs.longitude === null ||
    obs.altitudeM === null ||
    obs.altitudeM <= 0
  ) {
    return null;
  }
  const widthM = 2 * obs.altitudeM * Math.tan(((60 / 2) * Math.PI) / 180);
  const aspect = obs.width && obs.height && obs.width > 0 ? obs.height / obs.width : 0.75;
  const heightM = widthM * aspect;
  const dLat = heightM / 111_320;
  const dLon = widthM / (111_320 * Math.cos((obs.latitude * Math.PI) / 180));
  return [
    [obs.latitude - dLat / 2, obs.longitude - dLon / 2],
    [obs.latitude + dLat / 2, obs.longitude + dLon / 2],
  ];
}

/** Synchronizes aerial image overlays, drone GPS markers, and GeoJSON gain/loss polygons on Leaflet. */
function TemporalMapLayers({
  before,
  after,
  beforeUrl,
  afterUrl,
  overlayMode,
  geojson,
  bounds,
}: {
  before: ImageObservation | null;
  after: ImageObservation | null;
  beforeUrl: string | null;
  afterUrl: string | null;
  overlayMode: "none" | "before" | "after";
  geojson: GeoJsonFeatureCollection | null;
  bounds: [number, number, number, number] | null;
}) {
  const map = useMap();
  const groupRef = useRef<L.FeatureGroup | null>(null);

  useEffect(() => {
    const group = L.featureGroup().addTo(map);
    groupRef.current = group;
    return () => {
      group.remove();
      groupRef.current = null;
    };
  }, [map]);

  useEffect(() => {
    const group = groupRef.current;
    if (!group) return;
    group.clearLayers();

    if (overlayMode === "before" && beforeUrl) {
      const imgBounds = estimateObservationBounds(before);
      if (imgBounds) {
        group.addLayer(L.imageOverlay(beforeUrl, imgBounds, { opacity: 0.78 }));
      }
    } else if (overlayMode === "after" && afterUrl) {
      const imgBounds = estimateObservationBounds(after);
      if (imgBounds) {
        group.addLayer(L.imageOverlay(afterUrl, imgBounds, { opacity: 0.78 }));
      }
    }

    if (geojson && geojson.features.length > 0) {
      const geoLayer = L.geoJSON(geojson, {
        style: (feature) => {
          const changeType = (feature?.properties as { change_type?: string } | undefined)
            ?.change_type;
          const isGain = changeType === "gain";
          return {
            color: isGain ? "#15803d" : "#b91c1c",
            weight: 2,
            fillColor: isGain ? "#22c55e" : "#ef4444",
            fillOpacity: 0.45,
          };
        },
        onEachFeature: (feature, layer) => {
          const props = feature.properties as
            { change_type?: string; area_m2?: number; pixels?: number } | undefined;
          const label = props?.change_type === "gain" ? "Vegetation Gain" : "Vegetation Loss";
          const area = typeof props?.area_m2 === "number" ? `${props.area_m2.toFixed(1)} m²` : "—";
          layer.bindTooltip(`${label}: ${area}`, { sticky: true });
        },
      });
      group.addLayer(geoLayer);
    }

    const obsPoints: Array<{ obs: ImageObservation; label: string; color: string }> = [];
    if (before && before.latitude !== null && before.longitude !== null) {
      obsPoints.push({ obs: before, label: "Before (Baseline)", color: "#1d4ed8" });
    }
    if (after && after.latitude !== null && after.longitude !== null) {
      obsPoints.push({ obs: after, label: "After (Target)", color: "#7c3aed" });
    }

    for (const item of obsPoints) {
      const lat = item.obs.latitude as number;
      const lon = item.obs.longitude as number;
      const marker = L.circleMarker([lat, lon], {
        radius: 7,
        color: "#ffffff",
        weight: 2,
        fillColor: item.color,
        fillOpacity: 0.95,
      });
      marker.bindTooltip(
        `${item.label} · ${formatDateLabel(item.obs.capturedAt)} (${fileName(item.obs.filePath)})`,
        { direction: "top" },
      );
      group.addLayer(marker);
    }

    if (bounds) {
      // Rust spatial_change::bounds is [min_lon, min_lat, max_lon, max_lat].
      const [minLon, minLat, maxLon, maxLat] = bounds;
      map.fitBounds(
        [
          [minLat, minLon],
          [maxLat, maxLon],
        ],
        { padding: [24, 24], maxZoom: 18 },
      );
    } else if (obsPoints.length > 0) {
      const imgBounds = estimateObservationBounds(after) ?? estimateObservationBounds(before);
      if (imgBounds) {
        map.fitBounds(imgBounds, { padding: [24, 24], maxZoom: 18 });
      } else {
        const latLngs = obsPoints.map(
          (p) => [p.obs.latitude as number, p.obs.longitude as number] as [number, number],
        );
        if (latLngs.length === 1) {
          map.setView(latLngs[0], 17);
        } else {
          map.fitBounds(L.latLngBounds(latLngs), { padding: [36, 36], maxZoom: 17 });
        }
      }
    }
  }, [map, before, after, beforeUrl, afterUrl, overlayMode, geojson, bounds]);

  return null;
}

/** Interactive Leaflet map displaying draped aerial imagery, GPS markers, and gain/loss polygons. */
function TemporalChangeMap({
  before,
  after,
  spatial,
}: {
  before: ImageObservation | null;
  after: ImageObservation | null;
  spatial: SpatialChangeReport | null;
}) {
  const [basemap, setBasemap] = useState<BasemapKey>("satellite");
  const [overlayMode, setOverlayMode] = useState<"none" | "before" | "after">("after");
  const beforeFrame = useAerialFrameUrl(before?.filePath ?? "");
  const afterFrame = useAerialFrameUrl(after?.filePath ?? "");
  const activeTile = BASEMAPS[basemap];
  const bounds = spatial?.changeBounds ?? null;

  return (
    <div className="m10-footprint">
      <div className="m10-footprint__head">
        <span className="m10-footprint__title">Interactive Spatial Change Map</span>
        <div className="m10-footprint__controls">
          <div className="m10-footprint__legend">
            <span className="m10-legend-dot m10-legend-dot--gain">Vegetation Gain</span>
            <span className="m10-legend-dot m10-legend-dot--loss">Vegetation Loss</span>
          </div>
          <ButtonGroup minimal>
            <Button
              small
              active={overlayMode === "before"}
              text="Before Overlay"
              onClick={() => setOverlayMode("before")}
            />
            <Button
              small
              active={overlayMode === "after"}
              text="After Overlay"
              onClick={() => setOverlayMode("after")}
            />
            <Button
              small
              active={overlayMode === "none"}
              text="Basemap Only"
              onClick={() => setOverlayMode("none")}
            />
          </ButtonGroup>
          <ButtonGroup minimal>
            <Button
              small
              active={basemap === "satellite"}
              text="Satellite"
              onClick={() => setBasemap("satellite")}
            />
            <Button
              small
              active={basemap === "osm"}
              text="Street Map"
              onClick={() => setBasemap("osm")}
            />
          </ButtonGroup>
        </div>
      </div>

      <div className="m10-map-wrap">
        <MapContainer
          center={DEFAULT_MAP_VIEW.center}
          zoom={DEFAULT_MAP_VIEW.zoom}
          className="m10-leaflet-map"
          scrollWheelZoom
        >
          <TileLayer
            key={basemap}
            url={activeTile.url}
            attribution={activeTile.attribution}
            maxNativeZoom={activeTile.maxNativeZoom}
            maxZoom={20}
          />
          <TemporalMapLayers
            before={before}
            after={after}
            beforeUrl={beforeFrame.url}
            afterUrl={afterFrame.url}
            overlayMode={overlayMode}
            geojson={spatial?.geojson ?? null}
            bounds={bounds}
          />
        </MapContainer>
      </div>

      {bounds && (
        <div className="m10-footprint__coords">
          <span>
            SW: {bounds[1].toFixed(5)}, {bounds[0].toFixed(5)}
          </span>
          <span>
            NE: {bounds[3].toFixed(5)}, {bounds[2].toFixed(5)}
          </span>
        </div>
      )}
    </div>
  );
}

function SpatialComparabilityBanner({ status }: { status: SpatialComparability }) {
  if (status.status === "disjoint") {
    return (
      <Callout intent={Intent.WARNING} icon="warning-sign" title="Spatial Footprint Mismatch">
        The selected baseline and target images were captured{" "}
        <strong>{(status.distanceM / 1000).toFixed(2)} km</strong> apart. Verify that both sessions
        cover the same survey area before interpreting change metrics.
      </Callout>
    );
  }
  return null;
}

function comparabilityBadge(status: SpatialComparability): { label: string; intent: Intent } {
  if (status.status === "comparable") {
    return {
      label: `Co-located (${status.distanceM.toFixed(0)} m offset)`,
      intent: Intent.SUCCESS,
    };
  }
  if (status.status === "disjoint") {
    return {
      label: `Offset ${(status.distanceM / 1000).toFixed(2)} km`,
      intent: Intent.WARNING,
    };
  }
  return {
    label: "GPS overlap unverified",
    intent: Intent.NONE,
  };
}

type ComparisonBundle = {
  pairKey: string;
  report: SessionComparisonReport | null;
  error: string | null;
};

type TimelineBundle = {
  key: string;
  steps: TimelineStepSummary[];
};

export function TemporalComparePanel({
  projectId,
  sessions,
}: {
  projectId: string;
  sessions: Session[];
}) {
  const [beforeOverride, setBeforeOverride] = useState<string | null>(null);
  const [afterOverride, setAfterOverride] = useState<string | null>(null);
  const [threshold, setThreshold] = useState<number>(15);
  const [minAreaM2, setMinAreaM2] = useState<number>(10);
  const [runNonce, setRunNonce] = useState(0);

  const [bundle, setBundle] = useState<ComparisonBundle>({
    pairKey: "",
    report: null,
    error: null,
  });
  const [timelineBundle, setTimelineBundle] = useState<TimelineBundle>({
    key: "",
    steps: [],
  });
  const [history, setHistory] = useState<ComparisonRecord[]>([]);
  const [spatialState, setSpatialState] = useState<{
    pairKey: string;
    report: SpatialChangeReport | null;
    error: string | null;
  }>({ pairKey: "", report: null, error: null });
  const [isDetecting, setIsDetecting] = useState(false);
  const [isExporting, setIsExporting] = useState(false);
  const [exportNotice, setExportNotice] = useState<string | null>(null);

  const orderedSessions = useMemo(
    () =>
      [...sessions]
        .filter((s) => s.status === "active")
        .sort((a, b) => {
          if (Boolean(a.dateStart) !== Boolean(b.dateStart)) return a.dateStart ? -1 : 1;
          return (
            (a.dateStart ?? "").localeCompare(b.dateStart ?? "") ||
            a.createdAt.localeCompare(b.createdAt)
          );
        }),
    [sessions],
  );

  const selectableSessions = orderedSessions.length > 0 ? orderedSessions : sessions;
  const datedSessions = selectableSessions.filter((s) => Boolean(s.dateStart));
  const defaultPool = datedSessions.length >= 2 ? datedSessions : selectableSessions;

  const beforeId =
    beforeOverride && selectableSessions.some((s) => s.id === beforeOverride)
      ? beforeOverride
      : (defaultPool[0]?.id ?? "");

  const afterId =
    afterOverride && selectableSessions.some((s) => s.id === afterOverride)
      ? afterOverride
      : (defaultPool[defaultPool.length - 1]?.id ?? "");

  const hasDistinctPair = beforeId !== "" && afterId !== "" && beforeId !== afterId;
  const currentPairKey = hasDistinctPair
    ? `${projectId}:${beforeId}:${afterId}:${threshold}:${runNonce}`
    : "";

  const isRunning = hasDistinctPair && bundle.pairKey !== currentPairKey;
  const report = bundle.pairKey === currentPairKey ? bundle.report : null;
  const compareError = bundle.pairKey === currentPairKey ? bundle.error : null;

  const spatialPairKey = `${beforeId}:${afterId}:${minAreaM2}`;
  const spatial = spatialState.pairKey === spatialPairKey ? spatialState.report : null;
  const spatialError = spatialState.pairKey === spatialPairKey ? spatialState.error : null;

  // Automatically compare the selected session pair when valid.
  useEffect(() => {
    if (!hasDistinctPair || !currentPairKey) return;
    let cancelled = false;

    compareSessions(beforeId, afterId, threshold)
      .then(async (result) => {
        if (cancelled) return;
        setBundle({ pairKey: currentPairKey, report: result, error: null });
        try {
          const rows = await getChangeSummary(projectId);
          if (!cancelled) setHistory(rows);
        } catch {
          // History refresh is non-blocking.
        }
      })
      .catch((err: unknown) => {
        if (!cancelled) {
          setBundle({
            pairKey: currentPairKey,
            report: null,
            error: commandErrorMessage(err),
          });
        }
      });

    return () => {
      cancelled = true;
    };
  }, [hasDistinctPair, currentPairKey, beforeId, afterId, threshold, projectId]);

  // Load persisted comparison history for the active project.
  useEffect(() => {
    if (!projectId) return;
    let cancelled = false;

    getChangeSummary(projectId)
      .then((rows) => {
        if (!cancelled) setHistory(rows);
      })
      .catch(() => {
        if (!cancelled) setHistory([]);
      });

    return () => {
      cancelled = true;
    };
  }, [projectId]);

  // Load multi-session chronological trajectory when 2+ active sessions exist.
  const timelineKey = `${projectId}:${orderedSessions.length}:${threshold}:${runNonce}`;
  useEffect(() => {
    if (!projectId || orderedSessions.length < 2) return;
    let cancelled = false;

    compareProjectTimeline(projectId, threshold)
      .then((steps) => {
        if (!cancelled) setTimelineBundle({ key: timelineKey, steps });
      })
      .catch(() => {
        if (!cancelled) setTimelineBundle({ key: timelineKey, steps: [] });
      });

    return () => {
      cancelled = true;
    };
  }, [projectId, orderedSessions.length, threshold, timelineKey]);

  const timelineSteps = timelineBundle.key === timelineKey ? timelineBundle.steps : [];

  const handleDetectSpatial = async () => {
    if (!hasDistinctPair) return;
    setIsDetecting(true);
    try {
      const detected = await detectChangeAreas(beforeId, afterId, minAreaM2);
      setSpatialState({ pairKey: spatialPairKey, report: detected, error: null });
    } catch (err: unknown) {
      setSpatialState({
        pairKey: spatialPairKey,
        report: null,
        error: commandErrorMessage(err),
      });
    } finally {
      setIsDetecting(false);
    }
  };

  const handleExportComparison = async (comparisonId: string) => {
    setIsExporting(true);
    setExportNotice(null);
    try {
      const savedPath = await exportComparisonJson(comparisonId);
      setExportNotice(`Report exported to ${savedPath}`);
    } catch (err: unknown) {
      setExportNotice(`Export failed: ${commandErrorMessage(err)}`);
    } finally {
      setIsExporting(false);
    }
  };

  const maxLocationMagnitude = useMemo(() => {
    if (!report || report.locationMagnitudes.length === 0) return 100;
    const peak = Math.max(
      ...report.locationMagnitudes.map((entry) => entry.magnitude),
      report.significanceThreshold,
    );
    return Math.min(100, Math.max(20, Math.ceil(peak / 10) * 10));
  }, [report]);

  if (selectableSessions.length < 2) {
    return (
      <section className="m10-panel">
        <div className="m10-panel__head">
          <div>
            <h2 className="m10-panel__title">Before &amp; After Session Comparison</h2>
            <p className="m10-panel__subtitle">
              Compare aerial survey sessions from two distinct observation dates to quantify
              vegetation, land cover, and tree count changes.
            </p>
          </div>
        </div>
        <NonIdealState
          icon="comparison"
          title="At least two flight sessions required"
          description="Create at least two dated flight sessions with imported aerial imagery to run cross-period change analysis, or inspect intra-session observation dates below."
          action={
            <Button
              intent={Intent.PRIMARY}
              icon="folder-open"
              text="Open Image & Project Manager"
              onClick={() => openPlatformModule("module-01")}
            />
          }
        />
      </section>
    );
  }

  return (
    <div className="m10-stack">
      {/* 1. Control Bar */}
      <section className="m10-panel">
        <div className="m10-panel__head">
          <div>
            <h2 className="m10-panel__title">Before &amp; After Comparison</h2>
            <p className="m10-panel__subtitle">
              Select baseline and target survey sessions to evaluate vegetation change, land cover
              transitions, tree count deltas, and affected spatial zones.
            </p>
          </div>
          {report && (
            <div className="m10-badge-cluster">
              <Tag
                minimal
                round
                intent={comparabilityBadge(report.spatialComparability).intent}
                icon="geolocation"
              >
                {comparabilityBadge(report.spatialComparability).label}
              </Tag>
              <Tag minimal round icon="calendar">
                {report.intervalDays} day span
              </Tag>
            </div>
          )}
        </div>

        <div className="m10-controls-bar">
          <div className="m10-field">
            <span className="m10-field__label">Baseline Session (Before)</span>
            <HTMLSelect
              fill
              aria-label="Baseline session"
              value={beforeId}
              onChange={(event) => {
                setBeforeOverride(event.currentTarget.value);
                setExportNotice(null);
              }}
              options={selectableSessions.map((session) => ({
                label: `${session.name} (${session.dateStart?.slice(0, 10) ?? "Undated"})`,
                value: session.id,
              }))}
            />
          </div>

          <div className="m10-field">
            <span className="m10-field__label">Target Session (After)</span>
            <HTMLSelect
              fill
              aria-label="Target session"
              value={afterId}
              onChange={(event) => {
                setAfterOverride(event.currentTarget.value);
                setExportNotice(null);
              }}
              options={selectableSessions.map((session) => ({
                label: `${session.name} (${session.dateStart?.slice(0, 10) ?? "Undated"})`,
                value: session.id,
              }))}
            />
          </div>

          <div className="m10-field m10-field--compact">
            <span className="m10-field__label">Significance Threshold</span>
            <HTMLSelect
              fill
              aria-label="Significance threshold"
              value={String(threshold)}
              onChange={(event) => setThreshold(Number(event.currentTarget.value))}
              options={[
                { label: "5 pp (Sensitive)", value: "5" },
                { label: "10 pp (Moderate)", value: "10" },
                { label: "15 pp (Standard)", value: "15" },
                { label: "20 pp (Strict)", value: "20" },
                { label: "25 pp (Major only)", value: "25" },
              ]}
            />
          </div>

          <div className="m10-controls-bar__actions">
            <Button
              intent={Intent.PRIMARY}
              icon="comparison"
              text="Analyze Change"
              loading={isRunning}
              disabled={!hasDistinctPair}
              onClick={() => setRunNonce((n) => n + 1)}
            />
          </div>
        </div>

        {!hasDistinctPair && (
          <Callout
            intent={Intent.WARNING}
            icon="info-sign"
            title="Distinct sessions required"
            className="m10-callout-spaced"
          >
            Select two different flight sessions for the Baseline and Target periods.
          </Callout>
        )}

        {compareError && (
          <Callout
            intent={Intent.DANGER}
            icon="error"
            title="Unable to complete temporal comparison"
            className="m10-callout-spaced"
          >
            {compareError}
          </Callout>
        )}

        {isRunning && !report && (
          <div className="m10-loading">
            <Spinner size={20} />
            <span>Evaluating temporal change across sessions...</span>
          </div>
        )}

        {report && (
          <div className="m10-report-body">
            <SpatialComparabilityBanner status={report.spatialComparability} />

            {report.skippedImages.length > 0 && (
              <Callout
                intent={Intent.WARNING}
                icon="warning-sign"
                title={`${report.skippedImages.length} frame(s) excluded from period grouping`}
              >
                Frames without a valid EXIF capture timestamp or readiness flag are skipped rather
                than assigned a fallback file date:{" "}
                {report.skippedImages
                  .slice(0, 4)
                  .map((item) => `${fileName(item.filePath)} (${skipReasonText(item.reason)})`)
                  .join(", ")}
                {report.skippedImages.length > 4 ? "…" : "."}
              </Callout>
            )}

            {/* 2. KPI Summary Cards */}
            <div className="m10-kpi-grid">
              <div className="m10-kpi-card">
                <div className="m10-kpi-card__head">
                  <span className="m10-kpi-card__label">Vegetation Coverage</span>
                  <Tag
                    minimal
                    round
                    intent={
                      report.change.change > 0
                        ? Intent.SUCCESS
                        : report.change.change < 0
                          ? Intent.DANGER
                          : Intent.NONE
                    }
                  >
                    {report.change.change > 0
                      ? "Expansion"
                      : report.change.change < 0
                        ? "Decline"
                        : "Stable"}
                  </Tag>
                </div>
                <div className="m10-kpi-card__value">{formatSignedPp(report.change.change)}</div>
                <div className="m10-kpi-card__sub">
                  {report.beforeCoverage.coveragePercent.toFixed(1)}% →{" "}
                  {report.afterCoverage.coveragePercent.toFixed(1)}%
                </div>
                <div className="m10-kpi-card__foot">
                  Source: {formatSourceBadge(report.beforeCoverageSource)} →{" "}
                  {formatSourceBadge(report.afterCoverageSource)}
                </div>
              </div>

              <div className="m10-kpi-card">
                <div className="m10-kpi-card__head">
                  <span className="m10-kpi-card__label">Change Magnitude</span>
                  <Tag minimal round intent={LEVEL_INTENT[report.magnitudeLevel]}>
                    {LEVEL_LABEL[report.magnitudeLevel]} Severity
                  </Tag>
                </div>
                <div className="m10-kpi-card__value">{report.magnitude.toFixed(2)} pp</div>
                <div className="m10-kpi-card__sub">
                  Peak zone: {report.magnitudeSummary.maxMagnitude.toFixed(1)} pp · Mean:{" "}
                  {report.magnitudeSummary.meanMagnitude.toFixed(1)} pp
                </div>
                <div className="m10-kpi-card__foot">
                  Threshold: ±{report.significanceThreshold.toFixed(0)} pp over{" "}
                  {report.intervalDays} days
                </div>
              </div>

              <div className="m10-kpi-card">
                <div className="m10-kpi-card__head">
                  <span className="m10-kpi-card__label">Land Cover Changes</span>
                  <Tag
                    minimal
                    round
                    intent={report.landCoverAvailable ? Intent.PRIMARY : Intent.NONE}
                  >
                    {report.landCoverAvailable ? "Classified" : "Not Recorded"}
                  </Tag>
                </div>
                {report.landCoverAvailable ? (
                  <>
                    <div className="m10-kpi-card__value">
                      {report.landCoverSummary.changedCount} /{" "}
                      {report.landCoverSummary.totalLocations}
                    </div>
                    <div className="m10-kpi-card__sub">
                      {report.landCoverSummary.changedCount === 0
                        ? "Dominant class remained stable"
                        : `${report.landCoverSummary.changedCount} zone(s) shifted dominant class`}
                    </div>
                    <div className="m10-kpi-card__foot">
                      {Object.entries(report.landCoverSummary.transitions)
                        .slice(0, 2)
                        .map(([transition, count]) => `${transition} (${count})`)
                        .join(" · ")}
                    </div>
                  </>
                ) : (
                  <>
                    <div className="m10-kpi-card__value m10-kpi-card__value--muted">—</div>
                    <div className="m10-kpi-card__sub">
                      No land cover classification output recorded for both sessions.
                    </div>
                    <div className="m10-kpi-card__foot">
                      <Button
                        minimal
                        small
                        intent={Intent.PRIMARY}
                        icon="predictive-analysis"
                        text="Open Plugin System"
                        onClick={() => openPlatformModule("module-02")}
                      />
                    </div>
                  </>
                )}
              </div>

              <div className="m10-kpi-card">
                <div className="m10-kpi-card__head">
                  <span className="m10-kpi-card__label">Tree Count Changes</span>
                  <Tag
                    minimal
                    round
                    intent={report.treeCountAvailable ? Intent.PRIMARY : Intent.NONE}
                  >
                    {report.treeCountAvailable ? "Detected" : "Not Recorded"}
                  </Tag>
                </div>
                {report.treeCountAvailable ? (
                  <>
                    <div className="m10-kpi-card__value">
                      {report.treeCountSummary.netChange > 0 ? "+" : ""}
                      {report.treeCountSummary.netChange} trees
                    </div>
                    <div className="m10-kpi-card__sub">
                      {report.treeCountSummary.totalBefore} → {report.treeCountSummary.totalAfter}{" "}
                      detected crowns
                    </div>
                    <div className="m10-kpi-card__foot">
                      {report.treeCountSummary.increasedCount} gain ·{" "}
                      {report.treeCountSummary.decreasedCount} loss ·{" "}
                      {report.treeCountSummary.unchangedCount} stable
                    </div>
                  </>
                ) : (
                  <>
                    <div className="m10-kpi-card__value m10-kpi-card__value--muted">—</div>
                    <div className="m10-kpi-card__sub">
                      No tree detection plugin output recorded for both sessions.
                    </div>
                    <div className="m10-kpi-card__foot">
                      <Button
                        minimal
                        small
                        intent={Intent.PRIMARY}
                        icon="tree"
                        text="Open Plugin System"
                        onClick={() => openPlatformModule("module-02")}
                      />
                    </div>
                  </>
                )}
              </div>
            </div>

            {/* 3. Visual Before & After Viewer */}
            <VisualComparisonViewer
              before={report.before}
              after={report.after}
              beforeCoveragePercent={report.beforeCoverage.coveragePercent}
              afterCoveragePercent={report.afterCoverage.coveragePercent}
            />
          </div>
        )}
      </section>

      {/* 4. Regional Change Analysis, Land Cover & Tree Count Breakdown */}
      {report && (
        <section className="m10-panel">
          <div className="m10-panel__head">
            <div>
              <h2 className="m10-panel__title">Change Analysis &amp; Zone Breakdown</h2>
              <p className="m10-panel__subtitle">
                Per-plot and regional change magnitudes evaluated against the{" "}
                {report.significanceThreshold.toFixed(0)} pp significance threshold.
              </p>
            </div>
            <div className="m10-badge-cluster">
              <Tag minimal round intent={Intent.DANGER}>
                {report.locationMagnitudes.filter((item) => item.significant).length} significant
              </Tag>
              <Tag minimal round>
                {report.locationMagnitudes.length} matched zone(s)
              </Tag>
            </div>
          </div>

          {report.locationMagnitudes.length > 0 && (
            <div className="m10-bars">
              {report.locationMagnitudes.map((entry) => {
                const widthPct = Math.min(100, (entry.magnitude / maxLocationMagnitude) * 100);
                const thresholdPct = Math.min(
                  100,
                  (report.significanceThreshold / maxLocationMagnitude) * 100,
                );
                return (
                  <div key={entry.locationId} className="m10-bar-row">
                    <div className="m10-bar-row__label" title={entry.locationId}>
                      <span>{entry.locationId}</span>
                      <span className="m10-bar-row__delta">{formatSignedPp(entry.change, 1)}</span>
                    </div>
                    <div className="m10-bar-row__track">
                      <div
                        className={`m10-bar-row__fill ${
                          entry.significant
                            ? entry.change >= 0
                              ? "m10-bar-row__fill--gain"
                              : "m10-bar-row__fill--loss"
                            : "m10-bar-row__fill--minor"
                        }`}
                        style={{ width: `${widthPct}%` }}
                      />
                      <div
                        className="m10-bar-row__threshold"
                        style={{ left: `${thresholdPct}%` }}
                        title={`Significance threshold: ${report.significanceThreshold} pp`}
                      />
                    </div>
                    <div className="m10-bar-row__tag">
                      <Tag minimal round intent={LEVEL_INTENT[entry.level]}>
                        {LEVEL_LABEL[entry.level]}
                      </Tag>
                    </div>
                  </div>
                );
              })}
            </div>
          )}

          <div className="m10-table-wrap">
            <HTMLTable bordered striped interactive className="m10-table">
              <thead>
                <tr>
                  <th>Zone / Plot</th>
                  <th>Before (%)</th>
                  <th>After (%)</th>
                  <th>Net Change</th>
                  <th>Direction</th>
                  <th>Severity</th>
                  <th>Status</th>
                </tr>
              </thead>
              <tbody>
                {report.locationMagnitudes.map((entry) => (
                  <tr key={entry.locationId}>
                    <td>
                      <strong>{entry.locationId}</strong>
                    </td>
                    <td>{entry.before.toFixed(1)}%</td>
                    <td>{entry.after.toFixed(1)}%</td>
                    <td>{formatSignedPp(entry.change, 2)}</td>
                    <td>{DIRECTION_LABEL[entry.direction]}</td>
                    <td>
                      <Tag minimal round intent={LEVEL_INTENT[entry.level]}>
                        {LEVEL_LABEL[entry.level]}
                      </Tag>
                    </td>
                    <td>
                      <Tag minimal round intent={entry.significant ? Intent.PRIMARY : Intent.NONE}>
                        {entry.significant ? "Significant" : "Below threshold"}
                      </Tag>
                    </td>
                  </tr>
                ))}
              </tbody>
            </HTMLTable>
          </div>

          {(report.landCoverAvailable || report.treeCountAvailable) && (
            <div className="m10-subtables-grid">
              {report.landCoverAvailable && report.landCoverChanges.length > 0 && (
                <div className="m10-subtable-card">
                  <h3 className="m10-section-title">Land Cover Transitions</h3>
                  <HTMLTable bordered compact className="m10-table">
                    <thead>
                      <tr>
                        <th>Zone</th>
                        <th>Before Class</th>
                        <th>After Class</th>
                        <th>Transition</th>
                      </tr>
                    </thead>
                    <tbody>
                      {report.landCoverChanges.map((lc) => (
                        <tr key={lc.locationId}>
                          <td>{lc.locationId}</td>
                          <td>{lc.before}</td>
                          <td>{lc.after}</td>
                          <td>
                            <Tag minimal round intent={lc.changed ? Intent.WARNING : Intent.NONE}>
                              {lc.changed ? "Changed" : "Unchanged"}
                            </Tag>
                          </td>
                        </tr>
                      ))}
                    </tbody>
                  </HTMLTable>
                </div>
              )}

              {report.treeCountAvailable && report.treeCountChanges.length > 0 && (
                <div className="m10-subtable-card">
                  <h3 className="m10-section-title">Tree Crown Count Deltas</h3>
                  <HTMLTable bordered compact className="m10-table">
                    <thead>
                      <tr>
                        <th>Zone</th>
                        <th>Before</th>
                        <th>After</th>
                        <th>Delta</th>
                        <th>Trend</th>
                      </tr>
                    </thead>
                    <tbody>
                      {report.treeCountChanges.map((tc) => (
                        <tr key={tc.locationId}>
                          <td>{tc.locationId}</td>
                          <td>{tc.before}</td>
                          <td>{tc.after}</td>
                          <td>
                            {tc.change > 0 ? "+" : ""}
                            {tc.change}
                          </td>
                          <td>
                            <Tag
                              minimal
                              round
                              intent={
                                tc.direction === "bertambah"
                                  ? Intent.SUCCESS
                                  : tc.direction === "berkurang"
                                    ? Intent.DANGER
                                    : Intent.NONE
                              }
                            >
                              {TREE_DIRECTION_LABEL[tc.direction]}
                            </Tag>
                          </td>
                        </tr>
                      ))}
                    </tbody>
                  </HTMLTable>
                </div>
              )}
            </div>
          )}

          {report.unmatchedLocations.length > 0 && (
            <p className="m10-helper-note">
              Note: {report.unmatchedLocations.length} plot/zone identifier(s) appeared in only one
              period and were excluded from paired delta calculation (
              {report.unmatchedLocations.join(", ")}).
            </p>
          )}
        </section>
      )}

      {/* 5. Spatial Change Area Detection */}
      <section className="m10-panel">
        <div className="m10-panel__head">
          <div>
            <h2 className="m10-panel__title">Affected Areas &amp; Spatial Layer</h2>
            <p className="m10-panel__subtitle">
              Compare georeferenced vegetation masks across both sessions to extract contiguous gain
              and loss polygons and publish them to Map Explorer.
            </p>
          </div>
          {spatial && (
            <Button
              small
              intent={Intent.PRIMARY}
              icon="map"
              text="Open in Map Explorer"
              onClick={() => openPlatformModule("module-03")}
            />
          )}
        </div>

        <div className="m10-controls-bar">
          <div className="m10-field m10-field--compact">
            <span className="m10-field__label">Minimum Polygon Area</span>
            <HTMLSelect
              fill
              aria-label="Minimum polygon area in square meters"
              value={String(minAreaM2)}
              onChange={(event) => setMinAreaM2(Number(event.currentTarget.value))}
              options={[
                { label: "5 m² (Fine detail)", value: "5" },
                { label: "10 m² (Standard)", value: "10" },
                { label: "25 m² (Medium patches)", value: "25" },
                { label: "50 m² (Large zones)", value: "50" },
              ]}
            />
          </div>

          <div className="m10-controls-bar__actions">
            <Button
              icon="map-marker"
              intent={Intent.PRIMARY}
              text="Detect Affected Areas"
              loading={isDetecting}
              disabled={!hasDistinctPair}
              onClick={() => void handleDetectSpatial()}
            />
          </div>
        </div>

        {spatialError && (
          <Callout
            intent={Intent.DANGER}
            icon="error"
            title="Spatial area detection could not run"
            className="m10-callout-spaced"
          >
            {spatialError}
          </Callout>
        )}

        {spatial && (
          <div className="m10-spatial-results">
            <div className="m10-kpi-grid m10-kpi-grid--three">
              <div className="m10-kpi-card">
                <span className="m10-kpi-card__label">Vegetation Gain Area</span>
                <div className="m10-kpi-card__value m10-text-gain">
                  {spatial.gainAreaM2.toFixed(1)} m²
                </div>
                <div className="m10-kpi-card__sub">
                  {spatial.features.filter((f) => f.changeType === "gain").length} gain polygon(s)
                </div>
              </div>

              <div className="m10-kpi-card">
                <span className="m10-kpi-card__label">Vegetation Loss Area</span>
                <div className="m10-kpi-card__value m10-text-loss">
                  {spatial.lossAreaM2.toFixed(1)} m²
                </div>
                <div className="m10-kpi-card__sub">
                  {spatial.features.filter((f) => f.changeType === "loss").length} loss polygon(s)
                </div>
              </div>

              <div className="m10-kpi-card">
                <div className="m10-kpi-card__head">
                  <span className="m10-kpi-card__label">Affected Footprint</span>
                  <Tag minimal round intent={LEVEL_INTENT[spatial.magnitudeLevel]}>
                    {LEVEL_LABEL[spatial.magnitudeLevel]}
                  </Tag>
                </div>
                <div className="m10-kpi-card__value">
                  {spatial.changedFractionPercent.toFixed(1)}%
                </div>
                <div className="m10-kpi-card__sub">
                  Published layer: <strong>{spatial.layerName}</strong>
                </div>
              </div>
            </div>

            {spatial.geojson.features.length === 0 && (
              <Callout intent={Intent.SUCCESS} icon="tick-circle" title="No patches above minimum">
                No contiguous gain or loss regions exceeded {minAreaM2} m² across the overlapping
                footprint.
              </Callout>
            )}
          </div>
        )}

        <div className="m10-spatial-results">
          <TemporalChangeMap
            before={report?.before ?? null}
            after={report?.after ?? null}
            spatial={spatial}
          />
        </div>
      </section>

      {/* 6. Multi-Date Trajectory (Sequential Comparison) */}
      {timelineSteps.length >= 2 && (
        <section className="m10-panel">
          <div className="m10-panel__head">
            <div>
              <h2 className="m10-panel__title">Multi-Date Trajectory</h2>
              <p className="m10-panel__subtitle">
                Chronological step-by-step progression across all active dated flight sessions in
                this project.
              </p>
            </div>
            <Tag minimal round>
              {timelineSteps.length} sequential intervals
            </Tag>
          </div>

          <div className="m10-timeline-list">
            {timelineSteps.map((step) => (
              <div
                key={`${step.beforeSessionId}-${step.afterSessionId}`}
                className="m10-timeline-step"
              >
                <div className="m10-timeline-step__dates">
                  <strong>
                    {step.beforeSessionName} → {step.afterSessionName}
                  </strong>
                  <span>
                    {formatDateLabel(step.beforeDate)} → {formatDateLabel(step.afterDate)} (
                    {step.intervalDays}d)
                  </span>
                </div>
                <div className="m10-timeline-step__metrics">
                  <span>
                    {step.beforeCoveragePercent.toFixed(1)}% →{" "}
                    {step.afterCoveragePercent.toFixed(1)}%
                  </span>
                  <strong>{formatSignedPp(step.delta, 2)}</strong>
                  <Tag minimal round intent={LEVEL_INTENT[step.magnitudeLevel]}>
                    {LEVEL_LABEL[step.magnitudeLevel]}
                  </Tag>
                </div>
              </div>
            ))}
          </div>
        </section>
      )}

      {/* 7. Analysis Results & History */}
      <section className="m10-panel">
        <div className="m10-panel__head">
          <div>
            <h2 className="m10-panel__title">Analysis Results &amp; History</h2>
            <p className="m10-panel__subtitle">
              Saved temporal comparisons are automatically shared with Dashboard &amp; Reporting and
              can be exported as structured reports.
            </p>
          </div>
          <div className="m10-badge-cluster">
            {report && (
              <Button
                small
                icon="export"
                text="Export Current Report"
                loading={isExporting}
                onClick={() => void handleExportComparison(report.comparisonId)}
              />
            )}
            <Button
              small
              intent={Intent.PRIMARY}
              icon="dashboard"
              text="Open Dashboard & Reporting"
              onClick={() => openPlatformModule("module-11")}
            />
          </div>
        </div>

        {exportNotice && (
          <Callout intent={Intent.PRIMARY} icon="document" className="m10-callout-spaced">
            {exportNotice}
          </Callout>
        )}

        {history.length === 0 ? (
          <p className="m10-helper-note">
            No saved comparisons yet for this project. Run a comparison above to record a baseline
            vs. target summary.
          </p>
        ) : (
          <div className="m10-table-wrap">
            <HTMLTable bordered striped className="m10-table">
              <thead>
                <tr>
                  <th>Baseline Date</th>
                  <th>Target Date</th>
                  <th>Span</th>
                  <th>Coverage Shift</th>
                  <th>Net Delta</th>
                  <th>Severity</th>
                  <th>Export</th>
                </tr>
              </thead>
              <tbody>
                {history.slice(0, 8).map((row) => (
                  <tr key={row.id}>
                    <td>{formatDateLabel(row.beforeDate)}</td>
                    <td>{formatDateLabel(row.afterDate)}</td>
                    <td>{row.intervalDays} days</td>
                    <td>
                      {row.beforeValue.toFixed(1)}% → {row.afterValue.toFixed(1)}%
                    </td>
                    <td>
                      <strong>{formatSignedPp(row.delta, 2)}</strong>
                    </td>
                    <td>
                      <Tag minimal round intent={LEVEL_INTENT[row.magnitudeLevel]}>
                        {LEVEL_LABEL[row.magnitudeLevel]}
                      </Tag>
                    </td>
                    <td>
                      <Button
                        minimal
                        small
                        icon="download"
                        aria-label="Export comparison report"
                        onClick={() => void handleExportComparison(row.id)}
                      />
                    </td>
                  </tr>
                ))}
              </tbody>
            </HTMLTable>
          </div>
        )}
      </section>
    </div>
  );
}
