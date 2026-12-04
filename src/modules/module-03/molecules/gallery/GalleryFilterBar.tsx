import React from "react";
import { useI18n } from "../../../../lib/i18n";

export type GalleryFilterMode = "all" | "ortho" | "raster";

export interface GalleryFilterBarProps {
  activeFilter: GalleryFilterMode;
  onSelectFilter: (filter: GalleryFilterMode) => void;
  totalCount: number;
  orthoCount: number;
  rasterCount: number;
}

export const GalleryFilterBar: React.FC<GalleryFilterBarProps> = ({
  activeFilter,
  onSelectFilter,
  totalCount,
  orthoCount,
  rasterCount,
}) => {
  const { t } = useI18n();
  return (
    <div className="gallery-filter-bar">
      <button
        type="button"
        className={`gallery-filter-pill ${activeFilter === "all" ? "active" : ""}`}
        onClick={() => onSelectFilter("all")}
      >
        {t("m03.gallery.filterAll", { count: totalCount })}
      </button>
      <button
        type="button"
        className={`gallery-filter-pill ${activeFilter === "ortho" ? "active" : ""}`}
        onClick={() => onSelectFilter("ortho")}
      >
        {t("m03.gallery.filterOrtho", { count: orthoCount })}
      </button>
      <button
        type="button"
        className={`gallery-filter-pill ${activeFilter === "raster" ? "active" : ""}`}
        onClick={() => onSelectFilter("raster")}
      >
        {t("m03.gallery.filterRaster", { count: rasterCount })}
      </button>
    </div>
  );
};
