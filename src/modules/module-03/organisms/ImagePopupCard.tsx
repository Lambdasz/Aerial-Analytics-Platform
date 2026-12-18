import React, { useEffect, useState } from "react";
import { Icon } from "@blueprintjs/core";
import { useMap } from "react-leaflet";
import { useImageSync } from "../store/ImageSyncContext";
import type { DroneImageMetadata } from "../types/marker";
import { classifyGsdWarning, formatGsdCmPerPx } from "../lib/photoGsdNotice";
import { loadImageThumbnail } from "../../../lib/imagePreview";
import "../styles/ImagePopupCard.css";
import { useI18n } from "../../../lib/i18n";

interface ImagePopupCardProps {
  image: DroneImageMetadata;
}

export const ImagePopupCard: React.FC<ImagePopupCardProps> = ({ image }) => {
  const { t } = useI18n();
  const map = useMap();
  const { setActiveImage } = useImageSync();
  // Initial state mirrors the props: markers carry no thumbnail, so a lazy
  // fetch starts below (session-cached by loadImageThumbnail, so re-opening
  // the same image costs nothing). setState only fires in the async callback.
  const [thumbUrl, setThumbUrl] = useState<string>(image.thumbnail_url);
  const [thumbFailed, setThumbFailed] = useState(false);

  useEffect(() => {
    if (image.thumbnail_url || !image.file_path) return;
    let alive = true;
    loadImageThumbnail(image.file_path, image.file_size)
      .then((url) => {
        if (alive) setThumbUrl(url);
      })
      .catch(() => {
        if (alive) setThumbFailed(true);
      });
    return () => {
      alive = false;
    };
  }, [image.thumbnail_url, image.file_path, image.file_size]);

  const handleFocus = () => {
    map.flyTo([image.latitude, image.longitude], 20, { duration: 1.5 });
  };

  const handleOpenGallery = () => {
    setActiveImage(image.image_id, "map");
    window.dispatchEvent(new CustomEvent("open-gallery-tab"));
  };

  const gsdText = formatGsdCmPerPx(image.gsd_m);
  const gsdWarning = classifyGsdWarning(image.gsd_source);

  return (
    <div className="glass-popup-card">
      {thumbUrl ? (
        <img src={thumbUrl} alt={image.file_name} className="popup-thumbnail" loading="lazy" />
      ) : (
        <div
          className="popup-thumbnail"
          style={{
            display: "flex",
            alignItems: "center",
            justifyContent: "center",
            background: "var(--overlay-3)",
          }}
        >
          <Icon icon={thumbFailed ? "media" : "cloud-download"} size={20} />
        </div>
      )}
      <div
        style={{
          fontSize: "14px",
          fontWeight: 600,
          color: "var(--text)",
          marginBottom: "8px",
        }}
      >
        {image.file_name}
      </div>

      <div className="popup-telemetry">
        <span className="telemetry-label">{t("m03.popup.latLon")}</span>
        <span className="telemetry-value">
          {image.latitude.toFixed(4)}, {image.longitude.toFixed(4)}
        </span>

        <span className="telemetry-label">{t("m03.popup.altitude")}</span>
        <span className="telemetry-value">{image.altitude_agl.toFixed(1)}m AGL</span>

        <span className="telemetry-label">{t("m03.popup.heading")}</span>
        <span className="telemetry-value">
          {image.heading_deg === null ? "—" : `${Math.round(image.heading_deg)}°`}
        </span>

        {gsdText && (
          <>
            <span className="telemetry-label">{t("m03.popup.gsd")}</span>
            <span className="telemetry-value">{gsdText}</span>
          </>
        )}
      </div>

      {gsdWarning && (
        <div
          style={{
            marginTop: "8px",
            padding: "6px 8px",
            borderRadius: "8px",
            fontSize: "11px",
            lineHeight: 1.4,
            background:
              gsdWarning === "gps_altitude_msl" ? "var(--warning-tint)" : "var(--warning-tint)",
            border:
              gsdWarning === "gps_altitude_msl"
                ? "1px solid var(--warning)"
                : "1px solid var(--warning-border)",
            color: "var(--warning-text)",
          }}
        >
          {t(gsdWarning === "gps_altitude_msl" ? "m03.gsd.warnMsl" : "m03.gsd.warnHfov")}
        </div>
      )}

      <div
        style={{
          marginTop: "6px",
          fontSize: "10.5px",
          lineHeight: 1.35,
          color: "var(--text-muted)",
        }}
      >
        {t("m03.popup.estimateNote")}
      </div>

      <div style={{ margin: "12px 0", borderBottom: "1px solid var(--border)" }} />

      <div className="popup-actions">
        <div
          role="button"
          tabIndex={0}
          className="apple-popup-button primary"
          onClick={handleFocus}
          onKeyDown={(e) => {
            if (e.key === "Enter" || e.key === " ") {
              e.preventDefault();
              handleFocus();
            }
          }}
        >
          <Icon icon="zoom-to-fit" size={14} />
          <span>{t("m03.popup.focus")}</span>
        </div>
        <div
          role="button"
          tabIndex={0}
          className="apple-popup-button secondary"
          onClick={handleOpenGallery}
          onKeyDown={(e) => {
            if (e.key === "Enter" || e.key === " ") {
              e.preventDefault();
              handleOpenGallery();
            }
          }}
        >
          <Icon icon="media" size={14} />
          <span>{t("m03.popup.gallery")}</span>
        </div>
      </div>
    </div>
  );
};
