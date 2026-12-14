import React, { memo, useCallback, useEffect, useMemo, useRef, useState } from "react";
import * as L from "leaflet";
import { ImageOverlay, Popup, useMap } from "react-leaflet";
import type { LayerState } from "../types/layer";
import type { DroneImageMetadata } from "../types/marker";
import { estimatePhotoBounds, photoRotationDeg } from "../lib/photoFootprint";
import { setOverlayRotation } from "../lib/leaflet/rotatedImageOverlay";
import { ensureLayerPane } from "../lib/layerOrder";
import { flightSessionLayerId, groupMarkersBySession } from "../lib/sessionLayers";
import { loadImageThumbnail } from "../../../lib/imagePreview";
import { MIN_FLIGHT_PHOTO_ZOOM } from "../config/mapConfig";
import { useImageSync } from "../store/ImageSyncContext";
import { ImagePopupCard } from "./ImagePopupCard";
import { DroneImageMarker } from "./DroneImageMarker";

/** Concurrent thumbnail fetches — large multi-session flights must not stampede the backend. */
const THUMB_WORKERS = 6;

/** 1×1 transparent GIF — footprint clickable before its thumbnail exists. */
const PLACEHOLDER_URL =
  "data:image/gif;base64,R0lGODlhAQABAIAAAAAAAP///yH5BAEAAAAALAAAAAABAAEAAAIBRAA7";

interface FlightPhotoLayerProps {
  markers: ReadonlyArray<DroneImageMetadata>;
  layers: LayerState[];
  /** image_ids individually hidden from the Layers panel per-photo list. */
  hiddenPhotoIds?: ReadonlySet<string>;
}

interface PhotoOverlayProps {
  image: DroneImageMetadata;
  bounds: [[number, number], [number, number]];
  url: string;
  opacity: number;
  pane: string;
  onSelect: (imageId: string) => void;
}

/**
 * One flight photo: the unrotated footprint box, turned by the camera heading
 * about its centre, rendered inside its session's own Leaflet pane so stacking
 * order, opacity, and click hit-testing follow Layer List order.
 */
const PhotoOverlay = memo(function PhotoOverlay({
  image,
  bounds,
  url,
  opacity,
  pane,
  onSelect,
}: PhotoOverlayProps) {
  const overlayRef = useRef<L.ImageOverlay | null>(null);
  const rotation = photoRotationDeg(image);
  useEffect(() => {
    if (overlayRef.current) setOverlayRotation(overlayRef.current, rotation);
  }, [rotation]);
  return (
    <ImageOverlay
      ref={overlayRef}
      url={url}
      bounds={bounds}
      opacity={opacity}
      pane={pane}
      interactive
      eventHandlers={{
        click: (ev: L.LeafletMouseEvent) => {
          L.DomEvent.stopPropagation(ev.originalEvent);
          onSelect(image.image_id);
        },
      }}
    >
      <Popup pane="popupPane">
        <ImagePopupCard image={image} />
      </Popup>
    </ImageOverlay>
  );
});

interface VisibleSessionGroup {
  sessionId: string;
  layerId: string;
  paneName: string;
  opacity: number;
  zIndex: number;
  photos: ReadonlyArray<DroneImageMetadata>;
}

interface PartitionedPhotoItems {
  overlayImages: Array<{
    image: DroneImageMetadata;
    bounds: [[number, number], [number, number]];
    url: string;
    opacity: number;
    pane: string;
  }>;
  fallbackMarkers: Array<{ image: DroneImageMetadata; opacity: number }>;
}

/**
 * Renders active session flight photos as per-session estimated-footprint image overlays
 * (one Leaflet pane per session, turned by each photo's camera heading), falling back
 * to `<DroneImageMarker />` when altitude/footprint is missing or thumbnail loading fails.
 */
export const FlightPhotoLayer: React.FC<FlightPhotoLayerProps> = ({
  markers,
  layers,
  hiddenPhotoIds,
}) => {
  const map = useMap();
  const { setActiveImage } = useImageSync();
  const selectFromMap = useCallback(
    (imageId: string) => setActiveImage(imageId, "map"),
    [setActiveImage],
  );
  const [thumbs, setThumbs] = useState<Record<string, string>>({});
  const [failedThumbs, setFailedThumbs] = useState<Record<string, boolean>>({});
  const [currentZoom, setCurrentZoom] = useState<number>(() => map.getZoom());

  // Track map zoom changes so photos are automatically hidden & not loaded at zoom < 16
  useEffect(() => {
    const syncZoom = () => setCurrentZoom(map.getZoom());
    syncZoom();
    map.on("zoomend", syncZoom);
    return () => {
      map.off("zoomend", syncZoom);
    };
  }, [map]);

  // Allow clicks to pass through the layer while Geoman is actively drawing an AOI / Annotation
  useEffect(() => {
    const container = map.getContainer();
    const enablePassThrough = () => container.classList.add("map-drawing-passthrough");
    const disablePassThrough = () => container.classList.remove("map-drawing-passthrough");

    map.on("pm:drawstart", enablePassThrough);
    map.on("pm:drawend", disablePassThrough);
    return () => {
      map.off("pm:drawstart", enablePassThrough);
      map.off("pm:drawend", disablePassThrough);
      disablePassThrough();
    };
  }, [map]);

  const zoomAllowsRender = currentZoom >= MIN_FLIGHT_PHOTO_ZOOM;

  const visibleSessionGroups = useMemo<VisibleSessionGroup[]>(() => {
    const grouped = groupMarkersBySession(markers);
    const layerById = new Map(layers.map((layer) => [layer.layer_id, layer]));

    return Array.from(grouped.entries()).flatMap(([sessionId, photos]) => {
      const layerId = flightSessionLayerId(sessionId);
      const layerState = layerById.get(layerId);
      const isVisible = layerState ? layerState.is_visible : true;
      if (!isVisible) return [];

      const opacity = layerState?.opacity ?? 0.75;
      const zIndex = layerState?.z_index ?? 260;
      const paneName = ensureLayerPane(map, layerId, zIndex);
      return [{ sessionId, layerId, paneName, opacity, zIndex, photos }];
    });
  }, [markers, layers, map]);

  // Keep each session's Leaflet pane z-index synchronized when layers are reordered
  useEffect(() => {
    visibleSessionGroups.forEach((group) => {
      ensureLayerPane(map, group.layerId, group.zIndex);
    });
  }, [map, visibleSessionGroups]);

  const overlayCandidates = useMemo(() => {
    if (!zoomAllowsRender) return [];
    return visibleSessionGroups.flatMap((group) =>
      group.photos.filter(
        (m) =>
          Boolean(m.file_path) &&
          !hiddenPhotoIds?.has(m.image_id) &&
          estimatePhotoBounds(m) !== null,
      ),
    );
  }, [zoomAllowsRender, visibleSessionGroups, hiddenPhotoIds]);

  useEffect(() => {
    if (!zoomAllowsRender || overlayCandidates.length === 0) return;
    // Technical reason for mutable `let` and `while`: React useEffect cleanup must cancel
    // async thumbnail workers on unmount, and each of the 6 bounded-concurrency workers pulls
    // the next item lazily with sequential `await` via the shared `next` cursor; array
    // combinators (`.map`/`.forEach`) cannot enforce bounded sequential awaits or abort mid-queue.
    let cancelled = false;
    let next = 0;

    const worker = async () => {
      while (!cancelled && next < overlayCandidates.length) {
        const image = overlayCandidates[next];
        next += 1;
        try {
          const url = await loadImageThumbnail(image.file_path as string, image.file_size);
          if (cancelled) return;
          setThumbs((prev) => (prev[image.image_id] ? prev : { ...prev, [image.image_id]: url }));
        } catch {
          if (cancelled) return;
          setFailedThumbs((prev) =>
            prev[image.image_id] ? prev : { ...prev, [image.image_id]: true },
          );
        }
      }
    };

    void Promise.all(Array.from({ length: THUMB_WORKERS }, worker));
    return () => {
      cancelled = true;
    };
  }, [zoomAllowsRender, overlayCandidates]);

  if (!zoomAllowsRender || visibleSessionGroups.length === 0) return null;

  const { overlayImages, fallbackMarkers } = visibleSessionGroups.reduce<PartitionedPhotoItems>(
    (acc, group) => {
      group.photos
        .filter((image) => !hiddenPhotoIds?.has(image.image_id))
        .forEach((image) => {
          const bounds = estimatePhotoBounds(image);
          const thumbFailed = Boolean(failedThumbs[image.image_id]);
          if (!bounds || thumbFailed || !image.file_path) {
            acc.fallbackMarkers.push({ image, opacity: group.opacity });
          } else {
            acc.overlayImages.push({
              image,
              bounds,
              url: thumbs[image.image_id] ?? PLACEHOLDER_URL,
              opacity: group.opacity,
              pane: group.paneName,
            });
          }
        });
      return acc;
    },
    { overlayImages: [], fallbackMarkers: [] },
  );

  return (
    <>
      {overlayImages.map(({ image, bounds, url, opacity, pane }) => (
        <PhotoOverlay
          key={image.image_id}
          image={image}
          bounds={bounds}
          url={url}
          opacity={opacity}
          pane={pane}
          onSelect={selectFromMap}
        />
      ))}

      {fallbackMarkers.map(({ image, opacity }) => (
        <DroneImageMarker key={image.image_id} image={image} opacity={opacity} />
      ))}
    </>
  );
};
