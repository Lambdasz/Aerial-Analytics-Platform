import type { TFunction } from "../../../lib/i18n";

/** Display label of a layer category id (e.g. `image_overlay` → "Imagery"). */
export function formatCategoryLabel(category: string, t: TFunction): string {
  switch (category.toLowerCase()) {
    case "all":
      return t("m01.picker.all");
    case "image_overlay":
      return t("m03.category.imageOverlay");
    case "raster":
      return t("m03.category.raster");
    case "polygon":
      return t("m03.geom.polygon");
    case "spatial_result":
      return t("m03.category.spatialResult");
    case "aoi":
      return t("m03.tab.aoi");
    case "annotation":
      return t("m03.ann.title");
    default:
      return category.replace(/_/g, " ").replace(/\b\w/g, (c) => c.toUpperCase());
  }
}
