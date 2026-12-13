import * as L from "leaflet";
import { createDroneMarkerSvg } from "../markerSvg";

/**
 * Builds a Leaflet DivIcon instance for a drone photo marker.
 *
 * Deterministic; constructs a mutable Leaflet object (`L.divIcon`).
 */
export function createDroneDivIcon(
  headingDeg: number,
  isActive: boolean,
  opacity: number = 1,
): L.DivIcon {
  const svgIcon = createDroneMarkerSvg(headingDeg, isActive, opacity);

  return L.divIcon({
    className: "custom-drone-marker",
    html: svgIcon,
    iconSize: isActive ? [36, 36] : [24, 24],
    iconAnchor: isActive ? [18, 18] : [12, 12],
    popupAnchor: [0, -15],
  });
}
