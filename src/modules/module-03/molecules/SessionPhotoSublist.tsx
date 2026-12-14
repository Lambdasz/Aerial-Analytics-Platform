import React, { useMemo, useState } from "react";
import { Button, InputGroup, Tooltip } from "@blueprintjs/core";
import type { DroneImageMetadata } from "../types/marker";
import { filterSessionPhotos } from "../lib/sessionLayers";
import { useI18n } from "../../../lib/i18n";

interface SessionPhotoSublistProps {
  photos: ReadonlyArray<DroneImageMetadata>;
  hiddenPhotoIds?: ReadonlySet<string>;
  onTogglePhotoHidden?: (imageId: string) => void;
}

/**
 * List of individual photos embedded inside a session layer card (when the card is maximized).
 */
export const SessionPhotoSublist: React.FC<SessionPhotoSublistProps> = ({
  photos,
  hiddenPhotoIds,
  onTogglePhotoHidden,
}) => {
  const { t } = useI18n();
  const [query, setQuery] = useState("");

  const hiddenCount = useMemo(
    () => photos.filter((photo) => hiddenPhotoIds?.has(photo.image_id)).length,
    [photos, hiddenPhotoIds],
  );

  const filteredPhotos = useMemo(() => filterSessionPhotos(photos, query), [photos, query]);

  return (
    <div
      style={{
        marginTop: "12px",
        paddingTop: "10px",
        borderTop: "1px solid rgba(15, 23, 42, 0.08)",
      }}
    >
      <InputGroup
        small
        fill
        leftIcon="search"
        placeholder={t("m03.raster.filterPlaceholder")}
        value={query}
        onChange={(event) => setQuery(event.target.value)}
        style={{ marginBottom: "8px" }}
      />

      {hiddenCount > 0 && (
        <Button
          minimal
          small
          text={t("m03.raster.showAll")}
          onClick={() => {
            photos
              .filter((photo) => hiddenPhotoIds?.has(photo.image_id))
              .forEach((photo) => {
                onTogglePhotoHidden?.(photo.image_id);
              });
          }}
          style={{ marginBottom: "6px", paddingLeft: 0 }}
        />
      )}

      <div style={{ maxHeight: "240px", overflowY: "auto" }}>
        {filteredPhotos.length === 0 ? (
          <div style={{ fontSize: "11px", color: "var(--color-slate, #64748b)" }}>
            {t("m03.raster.noMatch")}
          </div>
        ) : (
          filteredPhotos.map((photo) => {
            const isHidden = hiddenPhotoIds?.has(photo.image_id) ?? false;
            return (
              <div
                key={photo.image_id}
                style={{
                  display: "flex",
                  alignItems: "center",
                  justifyContent: "space-between",
                  gap: "8px",
                  padding: "4px 0",
                  borderBottom: "1px solid var(--color-hairline-silver, rgba(15, 23, 42, 0.06))",
                }}
              >
                <span
                  title={photo.file_name}
                  style={{
                    flex: 1,
                    overflow: "hidden",
                    textOverflow: "ellipsis",
                    whiteSpace: "nowrap",
                    fontSize: "11px",
                    fontFamily: "monospace",
                    color: isHidden ? "var(--color-slate, #94a3b8)" : "var(--color-ink, #0f172a)",
                  }}
                >
                  {photo.file_name}
                </span>
                <Tooltip
                  content={isHidden ? t("m03.raster.showPhoto") : t("m03.raster.hidePhoto")}
                  placement="top"
                >
                  <Button
                    minimal
                    small
                    icon={isHidden ? "eye-off" : "eye-open"}
                    style={{
                      color: isHidden
                        ? "var(--color-slate, #94a3b8)"
                        : "var(--color-apple-blue, #007aff)",
                    }}
                    onClick={() => onTogglePhotoHidden?.(photo.image_id)}
                  />
                </Tooltip>
              </div>
            );
          })
        )}
      </div>
    </div>
  );
};
