import type { LayerPayload } from "../types/map";
import { extractLayerClassSwatches, type FeatureClassSwatch } from "./featureStyle";

export { extractLayerClassSwatches, type FeatureClassSwatch };

/**
 * Menentukan warna utama kotak legenda untuk satu layer hasil spasial.
 * Pure function.
 */
export function resolveLayerLegendColor(layer: LayerPayload): string {
  if ("color" in layer.display_preference && layer.display_preference.color) {
    return layer.display_preference.color;
  }
  return "#cccccc";
}

/**
 * Mengelompokkan layer hasil spasial berdasarkan sektor nama (format: "Nama - Sektor").
 *
 * Fungsi murni deterministik. Hanya menyertakan layer non-image_overlay.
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
