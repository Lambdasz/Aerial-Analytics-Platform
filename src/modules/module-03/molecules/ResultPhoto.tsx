import React, { useState, useSyncExternalStore } from "react";
import { Icon, type IconName } from "@blueprintjs/core";
import {
  getCachedStorageRoot,
  resolveImageSrc,
  subscribeStorageRoot,
} from "../lib/fieldResolution";
import { useI18n } from "../../../lib/i18n";

const SAFE_DATA_IMAGE_URL =
  /^data:image\/(?:avif|bmp|gif|jpe?g|png|webp);base64,[a-z0-9+/]+={0,2}$/i;

function isSafeResolvedImageSrc(src: string | null): src is string {
  if (!src) return false;
  return (
    src.startsWith("/") ||
    /^https?:\/\//i.test(src) ||
    /^blob:/i.test(src) ||
    /^asset:/i.test(src) ||
    SAFE_DATA_IMAGE_URL.test(src)
  );
}

export interface ResultPhotoProps {
  resultId: string;
  imageUrl?: string | null;
  size?: "small" | "medium" | "large";
  alt?: string;
  onClick?: () => void;
  /** Clean geometry icon fallback when the image fails to load (without "No Image" text). */
  fallbackIcon?: IconName;
  fallbackColor?: string;
}

export const ResultPhoto: React.FC<ResultPhotoProps> = ({
  resultId,
  imageUrl,
  size = "medium",
  alt: altProp,
  onClick,
  fallbackIcon,
  fallbackColor,
}) => {
  const { t } = useI18n();
  const alt = altProp ?? t("m03.pop.resultPhoto");
  // Re-render once the backend storage root finishes loading (convertFileSrc requires this root).
  const storageRoot = useSyncExternalStore(subscribeStorageRoot, getCachedStorageRoot);
  const resolvedSrc = resolveImageSrc(imageUrl, storageRoot);
  const safeResolvedSrc = isSafeResolvedImageSrc(resolvedSrc) ? resolvedSrc : null;
  const currentKey = `${resultId}_${safeResolvedSrc || ""}`;
  const [failedKey, setFailedKey] = useState<string | null>(null);
  const hasFailed = failedKey === currentKey;

  const dimensions =
    size === "small"
      ? { width: 44, height: 44, iconSize: 18, fontSize: 10 }
      : size === "large"
        ? { width: 140, height: 100, iconSize: 28, fontSize: 12 }
        : { width: 68, height: 52, iconSize: 22, fontSize: 11 };

  const handleKeyDown = (e: React.KeyboardEvent) => {
    if (onClick && (e.key === "Enter" || e.key === " ")) {
      e.preventDefault();
      onClick();
    }
  };

  // 1. Condition: No image or image failed to load
  if (!safeResolvedSrc || hasFailed) {
    if (fallbackIcon) {
      const accent = fallbackColor || "#22c55e";
      return (
        <div
          className="result-photo-geom-badge"
          onClick={onClick}
          onKeyDown={onClick ? handleKeyDown : undefined}
          role={onClick ? "button" : undefined}
          tabIndex={onClick ? 0 : undefined}
          style={{
            width: dimensions.width,
            height: dimensions.height,
            borderRadius: 10,
            background: `${accent}18`,
            border: `1px solid ${accent}40`,
            display: "flex",
            alignItems: "center",
            justifyContent: "center",
            color: accent,
            flexShrink: 0,
            cursor: onClick ? "pointer" : "default",
            userSelect: "none",
          }}
        >
          <Icon icon={fallbackIcon} size={dimensions.iconSize} color={accent} />
        </div>
      );
    }

    return (
      <div
        className="result-photo-placeholder no-image"
        onClick={onClick}
        onKeyDown={onClick ? handleKeyDown : undefined}
        role={onClick ? "button" : undefined}
        tabIndex={onClick ? 0 : undefined}
        style={{
          width: dimensions.width,
          height: dimensions.height,
          borderRadius: 6,
          background: "rgba(143, 153, 168, 0.12)",
          border: "1px dashed rgba(143, 153, 168, 0.3)",
          display: "flex",
          flexDirection: "column",
          alignItems: "center",
          justifyContent: "center",
          color: "#8a9ba8",
          flexShrink: 0,
          cursor: onClick ? "pointer" : "default",
          userSelect: "none",
        }}
        title={hasFailed ? t("m03.pop.photoFailed") : t("m03.pop.noPhoto")}
      >
        <Icon icon="media" size={dimensions.iconSize} />
        {size !== "small" && (
          <span style={{ fontSize: dimensions.fontSize, marginTop: 2, fontWeight: 500 }}>
            {hasFailed ? t("m03.pop.failed") : t("m03.thumb.noImage")}
          </span>
        )}
      </div>
    );
  }

  // 2. Condition: Photo available -> Display image
  return (
    <div
      className="result-photo-container"
      onClick={onClick}
      onKeyDown={onClick ? handleKeyDown : undefined}
      role={onClick ? "button" : undefined}
      tabIndex={onClick ? 0 : undefined}
      style={{
        width: dimensions.width,
        height: dimensions.height,
        borderRadius: 6,
        overflow: "hidden",
        border: "1px solid rgba(16, 22, 26, 0.15)",
        background: "#000",
        flexShrink: 0,
        position: "relative",
        cursor: onClick ? "pointer" : "default",
        display: "flex",
        alignItems: "center",
        justifyContent: "center",
      }}
    >
      <img
        src={safeResolvedSrc}
        alt={alt}
        loading="lazy"
        onError={() => setFailedKey(currentKey)}
        style={{
          width: "100%",
          height: "100%",
          objectFit: "cover",
          display: "block",
        }}
      />
    </div>
  );
};
