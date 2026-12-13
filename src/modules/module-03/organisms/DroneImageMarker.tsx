import React, { useRef, useEffect } from "react";
import { Marker, Popup } from "react-leaflet";
import type * as L from "leaflet";
import type { DroneImageMetadata } from "../types/marker";
import { ImagePopupCard } from "./ImagePopupCard";
import { useImageSync } from "../store/ImageSyncContext";
import { createDroneDivIcon } from "../lib/leaflet/markerIconBuilder";

interface DroneImageMarkerProps {
  image: DroneImageMetadata;
  opacity: number;
}

export const DroneImageMarker: React.FC<DroneImageMarkerProps> = ({ image, opacity = 1 }) => {
  const { activeImageId, setActiveImage, interactionSource } = useImageSync();
  const markerRef = useRef<L.Marker>(null);

  const isActive = activeImageId === image.image_id;

  useEffect(() => {
    // Programmatically open popup when activated from the Gallery
    if (isActive && interactionSource === "gallery") {
      markerRef.current?.openPopup();
    }
  }, [isActive, interactionSource]);

  const customIcon = createDroneDivIcon(image.heading_deg ?? 0, isActive, opacity);

  return (
    <Marker
      ref={markerRef}
      position={[image.latitude, image.longitude]}
      icon={customIcon}
      eventHandlers={{
        click: () => setActiveImage(image.image_id, "map"), // Flow B
      }}
    >
      <Popup>
        <ImagePopupCard image={image} />
      </Popup>
    </Marker>
  );
};
