import React, { memo, useCallback, useEffect, useMemo, useRef, useState } from "react";
import type L from "leaflet";
import { ImageOverlay, Pane, Popup, useMap } from "react-leaflet";
import type { LayerState } from "../types/layer";
import type { DroneImageMetadata } from "../types/marker";
import { estimatePhotoBounds, photoRotationDeg } from "../lib/photoFootprint";
import { setOverlayRotation } from "../lib/leaflet/rotatedImageOverlay";
import { loadImageThumbnail } from "../../../lib/imagePreview";
import { FLIGHT_PHOTOS_LAYER_ID, MIN_FLIGHT_PHOTO_ZOOM } from "../config/mapConfig";
import { useImageSync } from "../store/ImageSyncContext";
import { ImagePopupCard } from "./ImagePopupCard";
import { DroneImageMarker } from "./DroneImageMarker";

/** Concurrent thumbnail fetches — 817 frames must not stampede the backend. */
const THUMB_WORKERS = 6;

/** 1×1 transparent GIF — footprint clickable before its thumbnail exists. */
const PLACEHOLDER_URL =
  "data:image/gif;base64,R0lGODlhAQABAIAAAAAAAP///yH5BAEAAAAALAAAAAABAAEAAAIBRAA7";

export interface FlightPhotoLayerProps {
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
  onSelect: (imageId: string) => void;
}

/**
 * One flight photo: the unrotated footprint box, turned by the camera heading
 * about its centre. Memoised so a thumbnail arriving for one photo does not
 * reset every other overlay.
 */
const PhotoOverlay = memo(function PhotoOverlay({
  image,
  bounds,
  url,
  opacity,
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
      interactive
      eventHandlers={{
        click: () => onSelect(image.image_id),
      }}
    >
      <Popup pane="popupPane">
        <ImagePopupCard image={image} />
      </Popup>
    </ImageOverlay>
  );
});

/**
 * Renders session flight photos as estimated-footprint image overlays
 * (one frame per photo, turned by its camera heading) when a footprint can be
 * estimated, and falls
 * back to `<DroneImageMarker />` point markers when altitude is missing or
 * thumbnail loading fails — so geotagged Module 1 photos never disappear
 * silently on the map.
 *
 * Visibility/opacity follow the synthetic `flight_photos` entry the Layer
 * Manager publishes; before that state arrives the layer defaults to on.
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

  // Pantau perubahan zoom peta agar foto otomatis disembunyikan & tidak dimuat pada zoom < 16 (15z ke bawah)
  useEffect(() => {
    const syncZoom = () => setCurrentZoom(map.getZoom());
    syncZoom();
    map.on("zoomend", syncZoom);
    return () => {
      map.off("zoomend", syncZoom);
    };
  }, [map]);

  // Biarkan klik menembus foto & ortho saat Geoman aktif menggambar AOI / Anotasi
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

  const layerState = layers.find((l) => l.layer_id === FLIGHT_PHOTOS_LAYER_ID);
  const visible = layerState ? layerState.is_visible : true;
  const opacity = layerState?.opacity ?? 0.5;
  const paneZIndex = layerState?.z_index ?? 260;

  // Stack the photos by their position in the layer list (react-leaflet's <Pane>
  // applies its style only once, so the z-index is kept in sync here).
  useEffect(() => {
    const pane = map.getPane("flightPhotoPane");
    if (pane) pane.style.zIndex = String(paneZIndex);
  });
  const shouldRender = visible && currentZoom >= MIN_FLIGHT_PHOTO_ZOOM;

  const overlayCandidates = useMemo(
    () =>
      markers.filter(
        (m) => m.file_path && !hiddenPhotoIds?.has(m.image_id) && estimatePhotoBounds(m) !== null,
      ),
    [markers, hiddenPhotoIds],
  );

  useEffect(() => {
    if (!shouldRender || overlayCandidates.length === 0) return;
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
  }, [shouldRender, overlayCandidates]);

  if (!shouldRender) return null;

  const fallbackMarkers: DroneImageMetadata[] = [];
  const overlayImages: Array<{
    image: DroneImageMetadata;
    bounds: [[number, number], [number, number]];
    url: string;
  }> = [];

  for (const image of markers) {
    if (hiddenPhotoIds?.has(image.image_id)) continue;
    const bounds = estimatePhotoBounds(image);
    const thumbFailed = Boolean(failedThumbs[image.image_id]);
    if (!bounds || thumbFailed || !image.file_path) {
      fallbackMarkers.push(image);
    } else {
      overlayImages.push({
        image,
        bounds,
        url: thumbs[image.image_id] ?? PLACEHOLDER_URL,
      });
    }
  }

  return (
    <>
      <Pane
        name="flightPhotoPane"
        style={{ zIndex: paneZIndex }}
        className="aap-raster-click-layer"
      >
        {overlayImages.map(({ image, bounds, url }) => (
          <PhotoOverlay
            key={image.image_id}
            image={image}
            bounds={bounds}
            url={url}
            opacity={opacity}
            onSelect={selectFromMap}
          />
        ))}
      </Pane>

      {fallbackMarkers.map((image) => (
        <DroneImageMarker key={image.image_id} image={image} opacity={opacity} />
      ))}
    </>
  );
};
