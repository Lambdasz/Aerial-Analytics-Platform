import React, { useState } from "react";
import { Icon } from "@blueprintjs/core";
import { useI18n } from "../../../lib/i18n";

export interface SafeThumbnailProps {
  src?: string;
  filename: string;
  format?: string;
  extension?: string;
}

export const SafeThumbnail: React.FC<SafeThumbnailProps> = ({
  src,
  filename,
  format,
  extension,
}) => {
  const { t } = useI18n();
  const [hasError, setHasError] = useState(false);

  if (!src || hasError) {
    return (
      <div
        style={{
          width: "100%",
          height: "100%",
          display: "flex",
          flexDirection: "column",
          alignItems: "center",
          justifyContent: "center",
          background: "rgba(143, 153, 168, 0.12)",
          color: "#8a9ba8",
        }}
        title={t("m03.thumb.noPreview")}
      >
        <Icon icon="media" size={22} />
        <span style={{ fontSize: "9px", marginTop: "2px", fontWeight: 500 }}>
          {t("m03.thumb.noImage")}
        </span>
      </div>
    );
  }

  return (
    <>
      <img src={src} alt={filename} loading="lazy" onError={() => setHasError(true)} />
      <span className="gallery-thumb-tag">{(extension || format || "IMG").toUpperCase()}</span>
    </>
  );
};
