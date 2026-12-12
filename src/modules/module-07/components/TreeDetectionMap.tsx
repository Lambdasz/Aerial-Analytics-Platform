import React, { useEffect, useMemo, useRef, useState } from "react";
import * as L from "leaflet";
import {
  CircleMarker,
  ImageOverlay,
  MapContainer,
  Marker,
  Popup,
  Rectangle,
  TileLayer,
  Tooltip,
  useMap,
  useMapEvents,
} from "react-leaflet";
import MarkerClusterGroup from "react-leaflet-cluster";
import { Button, ButtonGroup, Intent, Slider, Tag } from "@blueprintjs/core";
import "leaflet/dist/leaflet.css";
import "leaflet.markercluster/dist/MarkerCluster.css";
import "leaflet.markercluster/dist/MarkerCluster.Default.css";

import { useI18n, type MessageKey } from "../../../lib/i18n";
import { buildDensityGrid } from "../treeDetectionLogic";
import type { DensityUnit, EditableTreeDetection } from "../types";

export type MapBasemap = "satellite" | "osm" | "light";

const BASEMAPS: Readonly<
  Record<
    MapBasemap,
    { labelKey: MessageKey; url: string; attribution: string; maxNativeZoom: number }
  >
> = {
  satellite: {
    labelKey: "m07.map.basemapSatellite",
    url: "https://server.arcgisonline.com/ArcGIS/rest/services/World_Imagery/MapServer/tile/{z}/{y}/{x}",
    attribution: "Tiles &copy; Esri",
    maxNativeZoom: 19,
  },
  osm: {
    labelKey: "m07.map.basemapStreet",
    url: "https://{s}.tile.openstreetmap.org/{z}/{x}/{y}.png",
    attribution: "&copy; OpenStreetMap contributors",
    maxNativeZoom: 19,
  },
  light: {
    labelKey: "m07.map.basemapLight",
    url: "https://{s}.basemaps.cartocdn.com/light_all/{z}/{x}/{y}{r}.png",
    attribution: "&copy; OpenStreetMap &copy; CARTO",
    maxNativeZoom: 20,
  },
};

export interface TreeDetectionMapProps {
  readonly runKey: string;
  readonly detections: readonly EditableTreeDetection[];
  readonly selectedId: string | null;
  readonly bounds: [number, number, number, number] | null;
  readonly overlayDataUrl: string | null;
  readonly densityUnit: DensityUnit;
  readonly isAddMode: boolean;
  readonly onToggleAddMode: () => void;
  readonly onSelectTree: (detectionId: string) => void;
  readonly onRemoveTree: (detectionId: string) => void;
  readonly onAddTreeAt: (latitude: number, longitude: number) => void;
}

function toLeafletBounds(
  bounds: [number, number, number, number] | null,
  detections: readonly EditableTreeDetection[],
): L.LatLngBounds | null {
  if (bounds && bounds[2] > bounds[0] && bounds[3] > bounds[1]) {
    return L.latLngBounds([bounds[1], bounds[0]], [bounds[3], bounds[2]]);
  }
  if (detections.length === 0) return null;
  return L.latLngBounds(detections.map((d) => [d.latitude, d.longitude] as [number, number]));
}

function createTreePinIcon(kind: "model" | "manual" | "edited" | "selected"): L.DivIcon {
  const fill =
    kind === "manual"
      ? "#0369a1"
      : kind === "edited"
        ? "#d97706"
        : kind === "selected"
          ? "#15803d"
          : "#16a34a";
  const ring = kind === "selected" ? "#16201c" : "#ffffff";
  const size = kind === "selected" ? 18 : 13;
  const strokeWidth = kind === "selected" ? 3 : 2;

  return L.divIcon({
    className: "m7-tree-pin-icon",
    html: `<span style="display:block;width:${size}px;height:${size}px;border-radius:999px;background:${fill};border:${strokeWidth}px solid ${ring};box-shadow:0 1px 4px rgba(0,0,0,0.35);"></span>`,
    iconSize: [size, size],
    iconAnchor: [size / 2, size / 2],
    popupAnchor: [0, -size / 2],
  });
}

function createClusterIcon(cluster: { getChildCount: () => number }): L.DivIcon {
  const count = cluster.getChildCount();
  const size = count >= 50 ? 40 : count >= 15 ? 34 : 28;
  return L.divIcon({
    html: `<div class="m7-cluster-badge" style="width:${size}px;height:${size}px;">${count}</div>`,
    className: "m7-cluster-wrapper",
    iconSize: L.point(size, size),
  });
}

function MapViewportSync({
  runKey,
  bounds,
  detections,
  selectedTree,
  fitTrigger,
}: {
  runKey: string;
  bounds: [number, number, number, number] | null;
  detections: readonly EditableTreeDetection[];
  selectedTree: EditableTreeDetection | null;
  fitTrigger: number;
}) {
  const map = useMap();
  const detectionsRef = useRef(detections);
  const selectedTreeRef = useRef(selectedTree);

  useEffect(() => {
    detectionsRef.current = detections;
  }, [detections]);

  useEffect(() => {
    selectedTreeRef.current = selectedTree;
  }, [selectedTree]);

  useEffect(() => {
    const target = toLeafletBounds(bounds, detectionsRef.current);
    if (target && target.isValid()) {
      map.fitBounds(target, { padding: [36, 36], maxZoom: 20, animate: true });
    }
  }, [bounds, fitTrigger, map, runKey]);

  const selectedTreeId = selectedTree?.detectionId ?? null;
  useEffect(() => {
    const tree = selectedTreeRef.current;
    if (!selectedTreeId || !tree) return;
    if (map.getZoom() < 18) {
      map.setView([tree.latitude, tree.longitude], 19, { animate: true });
    } else {
      map.panTo([tree.latitude, tree.longitude], { animate: true });
    }
  }, [map, selectedTreeId]);

  return null;
}

function TreePopupCard({
  tree,
  onSelectTree,
  onRemoveTree,
}: {
  tree: EditableTreeDetection;
  onSelectTree: (detectionId: string) => void;
  onRemoveTree: (detectionId: string) => void;
}) {
  const { t } = useI18n();
  return (
    <div className="m7-popup">
      <div className="m7-popup-title">{tree.detectionId}</div>
      <div className="m7-popup-grid">
        <span>{t("m07.map.popupSource")}</span>
        <strong>
          {tree.origin === "manual" ? t("m07.map.sourceManual") : t("m07.map.sourceModel")}
        </strong>
        <span>{t("m07.map.popupConfidence")}</span>
        <strong>{(tree.confidence * 100).toFixed(1)}%</strong>
        <span>{t("m07.map.popupCrownArea")}</span>
        <strong>{tree.areaM2.toFixed(1)} m²</strong>
        <span>{t("m07.map.popupCoords")}</span>
        <strong>
          {tree.latitude.toFixed(6)}, {tree.longitude.toFixed(6)}
        </strong>
      </div>
      <div className="m7-popup-actions">
        <Button
          small
          intent={Intent.PRIMARY}
          text={t("m07.map.inspectEdit")}
          onClick={() => onSelectTree(tree.detectionId)}
        />
        <Button
          small
          intent={Intent.DANGER}
          minimal
          text={t("m07.editor.remove")}
          onClick={() => onRemoveTree(tree.detectionId)}
        />
      </div>
    </div>
  );
}

function MapInteractionBridge({
  isAddMode,
  onAddTreeAt,
  onZoomChange,
}: {
  isAddMode: boolean;
  onAddTreeAt: (lat: number, lon: number) => void;
  onZoomChange: (zoom: number) => void;
}) {
  const map = useMapEvents({
    click(e) {
      if (isAddMode) {
        onAddTreeAt(Number(e.latlng.lat.toFixed(7)), Number(e.latlng.lng.toFixed(7)));
      }
    },
    zoomend() {
      onZoomChange(map.getZoom());
    },
  });

  useEffect(() => {
    onZoomChange(map.getZoom());
  }, [map, onZoomChange]);

  return null;
}

export const TreeDetectionMap: React.FC<TreeDetectionMapProps> = ({
  runKey,
  detections,
  selectedId,
  bounds,
  overlayDataUrl,
  densityUnit,
  isAddMode,
  onToggleAddMode,
  onSelectTree,
  onRemoveTree,
  onAddTreeAt,
}) => {
  const { t } = useI18n();
  const [basemap, setBasemap] = useState<MapBasemap>("satellite");
  const [showOverlay, setShowOverlay] = useState<boolean>(true);
  const [overlayOpacity, setOverlayOpacity] = useState<number>(0.8);
  const [showClusters, setShowClusters] = useState<boolean>(true);
  const [showDensityGrid, setShowDensityGrid] = useState<boolean>(false);
  const [zoom, setZoom] = useState<number>(18);
  const [fitTrigger, setFitTrigger] = useState<number>(0);

  const activeDetections = useMemo(
    () => detections.filter((d) => d.status !== "removed"),
    [detections],
  );
  const selectedTree = useMemo(
    () => activeDetections.find((d) => d.detectionId === selectedId) ?? null,
    [activeDetections, selectedId],
  );
  const densityCells = useMemo(
    () => (showDensityGrid ? buildDensityGrid(activeDetections, bounds, 4) : []),
    [activeDetections, bounds, showDensityGrid],
  );

  const overlayBounds = useMemo<[[number, number], [number, number]] | null>(() => {
    if (!bounds || bounds[2] <= bounds[0] || bounds[3] <= bounds[1]) return null;
    return [
      [bounds[1], bounds[0]],
      [bounds[3], bounds[2]],
    ];
  }, [bounds]);

  const initialCenter = useMemo<[number, number]>(() => {
    if (overlayBounds) {
      return [
        (overlayBounds[0][0] + overlayBounds[1][0]) / 2,
        (overlayBounds[0][1] + overlayBounds[1][1]) / 2,
      ];
    }
    if (activeDetections.length > 0) {
      return [activeDetections[0].latitude, activeDetections[0].longitude];
    }
    return [0, 0];
  }, [overlayBounds, activeDetections]);

  const icons = useMemo(
    () => ({
      model: createTreePinIcon("model"),
      manual: createTreePinIcon("manual"),
      edited: createTreePinIcon("edited"),
      selected: createTreePinIcon("selected"),
    }),
    [],
  );

  const bm = BASEMAPS[basemap];
  const useClusteredView = showClusters && activeDetections.length > 12 && zoom < 20;

  return (
    <div className={`m7-map-shell${isAddMode ? " m7-map-shell--add-mode" : ""}`}>
      <div className="m7-map-toolbar">
        <ButtonGroup minimal className="m7-map-basemap-group">
          {(Object.keys(BASEMAPS) as MapBasemap[]).map((key) => (
            <Button
              key={key}
              small
              active={basemap === key}
              text={t(BASEMAPS[key].labelKey)}
              onClick={() => setBasemap(key)}
            />
          ))}
        </ButtonGroup>

        <div className="m7-map-toolbar-divider" />

        <Button
          small
          minimal={!showOverlay}
          intent={showOverlay ? Intent.PRIMARY : Intent.NONE}
          icon="media"
          text={t("m07.map.overlay")}
          disabled={!overlayDataUrl || !overlayBounds}
          onClick={() => setShowOverlay((v) => !v)}
        />
        {showOverlay && overlayDataUrl && overlayBounds && (
          <div className="m7-opacity-control" title={t("m07.map.overlayOpacity")}>
            <Slider
              min={0.1}
              max={1}
              stepSize={0.05}
              labelRenderer={false}
              value={overlayOpacity}
              onChange={setOverlayOpacity}
            />
          </div>
        )}

        <Button
          small
          minimal={!showClusters}
          intent={showClusters ? Intent.SUCCESS : Intent.NONE}
          icon="grouped-bar-chart"
          text={t("m07.map.cluster")}
          onClick={() => setShowClusters((v) => !v)}
        />
        <Button
          small
          minimal={!showDensityGrid}
          intent={showDensityGrid ? Intent.WARNING : Intent.NONE}
          icon="grid-view"
          text={t("m07.map.densityGrid")}
          disabled={activeDetections.length === 0}
          onClick={() => setShowDensityGrid((v) => !v)}
        />

        <div className="m7-map-toolbar-divider" />

        <Button
          small
          intent={isAddMode ? Intent.PRIMARY : Intent.NONE}
          icon="add-location"
          text={isAddMode ? t("m07.map.clickToPlace") : t("m07.map.addTree")}
          onClick={onToggleAddMode}
        />
        <Button
          small
          minimal
          icon="zoom-to-fit"
          title={t("m07.map.fitBounds")}
          onClick={() => setFitTrigger((n) => n + 1)}
        />
      </div>

      {isAddMode && (
        <div className="m7-add-mode-banner" role="status">
          {t("m07.map.addModeHint")}
        </div>
      )}

      <MapContainer
        center={initialCenter}
        zoom={18}
        maxZoom={22}
        minZoom={2}
        className="m7-leaflet-container"
      >
        <TileLayer
          key={basemap}
          url={bm.url}
          attribution={bm.attribution}
          maxZoom={22}
          maxNativeZoom={bm.maxNativeZoom}
        />

        <MapViewportSync
          runKey={runKey}
          bounds={bounds}
          detections={activeDetections}
          selectedTree={selectedTree}
          fitTrigger={fitTrigger}
        />
        <MapInteractionBridge
          isAddMode={isAddMode}
          onAddTreeAt={onAddTreeAt}
          onZoomChange={setZoom}
        />

        {showOverlay && overlayDataUrl && overlayBounds && (
          <ImageOverlay
            url={overlayDataUrl}
            bounds={overlayBounds}
            opacity={overlayOpacity}
            className="m7-crisp-overlay"
          />
        )}

        {showDensityGrid &&
          densityCells.map((cell) => {
            const displayDensity =
              densityUnit === "per_ha"
                ? `${cell.densityPerHa.toFixed(1)} ${t("m07.metrics.unitPerHa")}`
                : `${(cell.count / cell.areaM2).toFixed(4)} ${t("m07.metrics.unitPerM2")}`;
            return (
              <Rectangle
                key={cell.id}
                bounds={cell.bounds}
                pathOptions={{
                  color: "#15803d",
                  weight: 1,
                  fillColor:
                    cell.intensity > 0.66
                      ? "#15803d"
                      : cell.intensity > 0.33
                        ? "#22c55e"
                        : "#86efac",
                  fillOpacity: 0.16 + cell.intensity * 0.32,
                }}
              >
                <Tooltip sticky>
                  <strong>{t("m07.map.densityCellTrees", { count: cell.count })}</strong> ·{" "}
                  {displayDensity} ({Math.round(cell.areaM2)} m²)
                </Tooltip>
              </Rectangle>
            );
          })}

        {useClusteredView ? (
          <MarkerClusterGroup
            chunkedLoading
            maxClusterRadius={44}
            spiderfyOnMaxZoom
            showCoverageOnHover={false}
            disableClusteringAtZoom={20}
            iconCreateFunction={createClusterIcon}
          >
            {activeDetections.map((tree) => {
              const kind =
                tree.detectionId === selectedId
                  ? "selected"
                  : tree.origin === "manual"
                    ? "manual"
                    : tree.status === "edited"
                      ? "edited"
                      : "model";
              return (
                <Marker
                  key={tree.detectionId}
                  position={[tree.latitude, tree.longitude]}
                  icon={icons[kind]}
                  eventHandlers={{
                    click: () => onSelectTree(tree.detectionId),
                  }}
                >
                  <Tooltip direction="top" offset={[0, -8]}>
                    {tree.detectionId} · {(tree.confidence * 100).toFixed(0)}%
                  </Tooltip>
                  <Popup>
                    <TreePopupCard
                      tree={tree}
                      onSelectTree={onSelectTree}
                      onRemoveTree={onRemoveTree}
                    />
                  </Popup>
                </Marker>
              );
            })}
          </MarkerClusterGroup>
        ) : (
          activeDetections.map((tree) => {
            const isSelected = tree.detectionId === selectedId;
            const fillColor =
              tree.origin === "manual"
                ? "#0369a1"
                : tree.status === "edited"
                  ? "#d97706"
                  : "#16a34a";
            const radius = isSelected ? 9 : zoom >= 20 ? 7 : 5.5;
            return (
              <CircleMarker
                key={tree.detectionId}
                center={[tree.latitude, tree.longitude]}
                radius={radius}
                pathOptions={{
                  color: isSelected ? "#16201c" : "#ffffff",
                  weight: isSelected ? 3 : 2,
                  fillColor,
                  fillOpacity: 0.9,
                }}
                eventHandlers={{
                  click: () => onSelectTree(tree.detectionId),
                }}
              >
                <Tooltip direction="top" offset={[0, -6]}>
                  {tree.detectionId} · {(tree.confidence * 100).toFixed(0)}%
                </Tooltip>
                <Popup>
                  <TreePopupCard
                    tree={tree}
                    onSelectTree={onSelectTree}
                    onRemoveTree={onRemoveTree}
                  />
                </Popup>
              </CircleMarker>
            );
          })
        )}
      </MapContainer>

      <div className="m7-map-legend" aria-label={t("m07.map.legendAria")}>
        <div className="m7-legend-item">
          <span className="m7-legend-dot m7-legend-dot--model" />
          <span>{t("m07.map.legendModel")}</span>
        </div>
        <div className="m7-legend-item">
          <span className="m7-legend-dot m7-legend-dot--manual" />
          <span>{t("m07.map.legendManual")}</span>
        </div>
        <div className="m7-legend-item">
          <span className="m7-legend-dot m7-legend-dot--edited" />
          <span>{t("m07.map.legendEdited")}</span>
        </div>
        <div className="m7-legend-item">
          <Tag minimal round className="m7-zoom-tag">
            {t("m07.map.zoomTag", { zoom })}
          </Tag>
        </div>
      </div>
    </div>
  );
};
