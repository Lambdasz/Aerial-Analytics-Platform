import React, { useEffect, useRef } from "react";
import { useMap } from "react-leaflet";
import { Button, Tooltip } from "@blueprintjs/core";
import * as L from "leaflet";
import { DEFAULT_MAP_VIEW } from "../config/mapConfig";
import { useMapZoom } from "../hooks/useMapZoom";
import "../styles/MapViewControlBar.css";
import { useI18n } from "../../../lib/i18n";
import { localizeError } from "../../../lib/i18n/errors";

export interface MapViewControlBarProps {
  /** Active state of the spatial measurement tool (Distance / Area & Perimeter). */
  isMeasuring?: boolean;
  /** Toggle callback for the spatial measurement tool. */
  onToggleMeasure?: () => void;
}

export const MapViewControlBar: React.FC<MapViewControlBarProps> = ({
  isMeasuring = false,
  onToggleMeasure,
}) => {
  const { t } = useI18n();
  const map = useMap();
  const zoom = useMapZoom();
  const barRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    const el = barRef.current;
    if (!el) return;
    L.DomEvent.disableClickPropagation(el);
    L.DomEvent.disableScrollPropagation(el);
  }, []);

  const handleZoomIn = () => map.zoomIn();
  const handleZoomOut = () => map.zoomOut();

  // FitBounds: Frame all project layers (AOI, Spatial Results, Orthomosaic) or fall back to default bounds
  const handleFitBounds = () => {
    const bounds = L.latLngBounds([]);

    map.eachLayer((layer) => {
      // Ignore base tile layers
      if (layer instanceof L.TileLayer) return;

      if (
        "getBounds" in layer &&
        typeof (layer as { getBounds: () => L.LatLngBounds }).getBounds === "function"
      ) {
        try {
          const b = (layer as { getBounds: () => L.LatLngBounds }).getBounds();
          if (b && typeof b.isValid === "function" && b.isValid()) {
            bounds.extend(b);
          }
        } catch {
          // Ignore layers without valid bounds
        }
      } else if (
        "getLatLng" in layer &&
        typeof (layer as { getLatLng: () => L.LatLng }).getLatLng === "function"
      ) {
        try {
          const latlng = (layer as { getLatLng: () => L.LatLng }).getLatLng();
          if (latlng) bounds.extend(latlng);
        } catch {
          // Ignore layers without valid latlng
        }
      }
    });

    if (bounds.isValid()) {
      map.fitBounds(bounds, { padding: [40, 40], animate: true, duration: 1.5 });
    } else {
      map.fitBounds(DEFAULT_MAP_VIEW.bounds, { padding: [40, 40], animate: true, duration: 1.5 });
    }
  };

  // Reset North / Return to center of Kariangau orthomosaic
  const handleResetNorth = () => {
    map.flyTo(DEFAULT_MAP_VIEW.center, DEFAULT_MAP_VIEW.zoom, { animate: true, duration: 1.5 });
  };

  // HTML5 Native Fullscreen
  const handleFullscreen = () => {
    const elem = document.documentElement;
    if (!document.fullscreenElement) {
      elem.requestFullscreen().catch((err: unknown) => {
        const errorMsg = localizeError(err);
        console.error(`Gagal masuk ke mode Fullscreen: ${errorMsg}`);
      });
    } else {
      void document.exitFullscreen();
    }
  };

  return (
    <div ref={barRef} className="map-view-control-bar">
      {/* Zoom Controllers */}
      <div className="control-capsule">
        <Tooltip content={t("m03.control.zoomIn")} placement="left">
          <Button icon="plus" minimal onClick={handleZoomIn} />
        </Tooltip>

        <div className="control-divider" />

        <div className="zoom-indicator">{zoom}z</div>

        <div className="control-divider" />

        <Tooltip content={t("m03.control.zoomOut")} placement="left">
          <Button icon="minus" minimal onClick={handleZoomOut} />
        </Tooltip>
      </div>

      {/* Navigation & Measurement Controllers */}
      <div className="control-capsule">
        {onToggleMeasure && (
          <>
            <Tooltip
              content={isMeasuring ? t("m03.control.closeMeasure") : t("m03.control.measure")}
              placement="left"
            >
              <Button
                icon="path"
                minimal
                className={isMeasuring ? "measure-toggle-active" : undefined}
                onClick={onToggleMeasure}
              />
            </Tooltip>
            <div className="control-divider" />
          </>
        )}

        <Tooltip content={t("m03.control.fitProject")} placement="left">
          <Button icon="zoom-to-fit" minimal onClick={handleFitBounds} />
        </Tooltip>

        <div className="control-divider" />

        <Tooltip content={t("m03.control.resetView")} placement="left">
          <Button icon="locate" minimal onClick={handleResetNorth} />
        </Tooltip>

        <div className="control-divider" />

        <Tooltip content={t("m03.control.fullscreen")} placement="left">
          <Button icon="fullscreen" minimal onClick={handleFullscreen} />
        </Tooltip>
      </div>
    </div>
  );
};
