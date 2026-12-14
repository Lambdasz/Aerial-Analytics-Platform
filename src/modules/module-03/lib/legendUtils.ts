import type { LayerPayload } from "../types/map";
import { extractLayerClassSwatches, type FeatureClassSwatch } from "./featureStyle";

export { extractLayerClassSwatches, type FeatureClassSwatch };

/**
 * Determines the primary legend swatch color for a spatial result layer.
 * Pure function.
 */
export function resolveLayerLegendColor(layer: LayerPayload): string {
  if ("color" in layer.display_preference && layer.display_preference.color) {
    return layer.display_preference.color;
  }
  return "#cccccc";
}

/**
 * Groups spatial result layers by the sector suffix in their name (format: "Name - Sector").
 *
 * Pure deterministic function. Includes only non-image_overlay layers.
 */
export function groupLayersBySector(layers: LayerPayload[]): Record<string, LayerPayload[]> {
  const legendItems = layers.filter((layer) => layer.display_preference.type !== "image_overlay");
  const groups: Record<string, typeof legendItems> = {};

  legendItems.forEach((layer) => {
    const parts = layer.layer_name.split(" - ");
    // "" = no sector; the legend shows it as "General" in the UI language.
    const sector = parts.length > 1 ? parts[1] : "";
    const name = parts[0];
    if (!groups[sector]) groups[sector] = [];
    groups[sector].push({ ...layer, layer_name: name });
  });

  return groups;
}
