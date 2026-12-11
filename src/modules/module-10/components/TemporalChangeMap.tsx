import { useEffect, useRef, useState } from "react";
import * as L from "leaflet";
import { MapContainer, TileLayer, useMap } from "react-leaflet";
import { Button, ButtonGroup } from "@blueprintjs/core";

import "../../module-03/leaflet-setup";
import { BASEMAPS, type BasemapKey, DEFAULT_MAP_VIEW } from "../../module-03/config/mapConfig";
import { useAerialFrameUrl } from "../hooks/useAerialFrameUrl";
import type {
  GeoJsonFeatureCollection,
  ImageObservation,
  SpatialChangeReport,
} from "../types/temporal";
import { estimateObservationBounds, fileName, formatDateLabel } from "../utils/formatters";
import { useI18n } from "../../../lib/i18n";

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
  const { t } = useI18n();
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
          const label = props?.change_type === "gain" ? t("m10.map.gain") : t("m10.map.loss");
          const area = typeof props?.area_m2 === "number" ? `${props.area_m2.toFixed(1)} m²` : "—";
          layer.bindTooltip(`${label}: ${area}`, { sticky: true });
        },
      });
      group.addLayer(geoLayer);
    }

    const obsPoints: Array<{ obs: ImageObservation; label: string; color: string }> = [];
    if (before && before.latitude !== null && before.longitude !== null) {
      obsPoints.push({ obs: before, label: t("m10.vis.beforeBaseline"), color: "#1d4ed8" });
    }
    if (after && after.latitude !== null && after.longitude !== null) {
      obsPoints.push({ obs: after, label: t("m10.vis.afterTarget"), color: "#7c3aed" });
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
  }, [map, before, after, beforeUrl, afterUrl, overlayMode, geojson, bounds, t]);

  return null;
}

export function TemporalChangeMap({
  before,
  after,
  spatial,
}: {
  before: ImageObservation | null;
  after: ImageObservation | null;
  spatial: SpatialChangeReport | null;
}) {
  const { t } = useI18n();
  const [basemap, setBasemap] = useState<BasemapKey>("satellite");
  const [overlayMode, setOverlayMode] = useState<"none" | "before" | "after">("after");
  const beforeFrame = useAerialFrameUrl(before?.filePath ?? "");
  const afterFrame = useAerialFrameUrl(after?.filePath ?? "");
  const activeTile = BASEMAPS[basemap];
  const bounds = spatial?.changeBounds ?? null;

  return (
    <div className="m10-footprint">
      <div className="m10-footprint__head">
        <span className="m10-footprint__title">{t("m10.map.title")}</span>
        <div className="m10-footprint__controls">
          <div className="m10-footprint__legend">
            <span className="m10-legend-dot m10-legend-dot--gain">{t("m10.map.gain")}</span>
            <span className="m10-legend-dot m10-legend-dot--loss">{t("m10.map.loss")}</span>
          </div>
          <ButtonGroup minimal>
            <Button
              small
              active={overlayMode === "before"}
              text={t("m10.map.beforeOverlay")}
              onClick={() => setOverlayMode("before")}
            />
            <Button
              small
              active={overlayMode === "after"}
              text={t("m10.map.afterOverlay")}
              onClick={() => setOverlayMode("after")}
            />
            <Button
              small
              active={overlayMode === "none"}
              text={t("m10.map.basemapOnly")}
              onClick={() => setOverlayMode("none")}
            />
          </ButtonGroup>
          <ButtonGroup minimal>
            <Button
              small
              active={basemap === "satellite"}
              text={t("m03.basemap.satellite")}
              onClick={() => setBasemap("satellite")}
            />
            <Button
              small
              active={basemap === "osm"}
              text={t("m10.map.street")}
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
