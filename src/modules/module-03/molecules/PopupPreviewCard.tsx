import React from "react";
import { Icon } from "@blueprintjs/core";
import type { SpatialResult } from "../types/map";
import type { FieldDef } from "../types/spatialResult";
import { formatFieldValue, isSafeImageUrl, resolveFeaturePhoto } from "../lib/fieldResolution";
import { useI18n } from "../../../lib/i18n";

export interface PopupPreviewCardProps {
  layerName: string;
  displayColor?: string;
  layerImageUrl?: string | null;
  feature: SpatialResult | null;
  fields: FieldDef[];
  draftValues?: Record<string, unknown>;
}

export const PopupPreviewCard: React.FC<PopupPreviewCardProps> = ({
  layerName,
  layerImageUrl,
  feature,
  fields,
  draftValues = {},
}) => {
  const { t } = useI18n();
  const props: Record<string, unknown> = {
    ...(feature?.properties || {}),
    ...draftValues,
  };

  const rawImg =
    (props.image_url as string | undefined) ??
    feature?.image_url ??
    (props.photo_url as string | undefined) ??
    layerImageUrl;

  const resolvedPhoto = resolveFeaturePhoto(rawImg, layerImageUrl);
  // Guard the sink itself: only an allowlisted image URL may reach the <img> source.
  const safePhoto = resolvedPhoto && isSafeImageUrl(resolvedPhoto) ? resolvedPhoto : null;
  const visibleFields = fields.filter((f) => f.visible !== false);

  return (
    <div
      style={{
        background: "#ffffff",
        borderRadius: "16px",
        padding: "16px 18px",
        boxShadow: "0 4px 20px -2px rgba(0, 0, 0, 0.06), 0 1px 4px rgba(0, 0, 0, 0.03)",
        border: "none",
        fontFamily: "var(--font-sf-pro-text, -apple-system, BlinkMacSystemFont, sans-serif)",
        position: "relative",
      }}
    >
      {/* Header Nama Layer & Sumber */}
      <div
        style={{
          display: "flex",
          alignItems: "flex-start",
          justifyContent: "space-between",
          marginBottom: "12px",
          gap: "8px",
        }}
      >
        <div
          style={{
            fontSize: "15px",
            fontWeight: 700,
            color: "var(--color-ink, #0f172a)",
            letterSpacing: "-0.2px",
            lineHeight: 1.35,
            wordBreak: "break-word",
          }}
        >
          {layerName || t("m03.imp.layerName")}
        </div>
        <span
          style={{
            fontSize: "11px",
            color: "#94a3b8",
            fontWeight: 500,
            flexShrink: 0,
            paddingTop: "2px",
          }}
        >
          {feature?.source || "manual"}
        </span>
      </div>

      {/* Foto Pratinjau */}
      {safePhoto ? (
        <div
          style={{
            position: "relative",
            marginBottom: "12px",
            borderRadius: "12px",
            overflow: "hidden",
            background: "#0f172a",
            boxShadow: "0 4px 12px rgba(0, 0, 0, 0.1)",
            border: "1px solid rgba(0, 0, 0, 0.08)",
          }}
        >
          <img
            src={safePhoto}
            alt={t("m03.pop.preview")}
            style={{
              width: "100%",
              height: "140px",
              objectFit: "cover",
              display: "block",
            }}
            onError={(e) => {
              (e.currentTarget.parentElement as HTMLElement).style.display = "none";
            }}
          />
          <div
            style={{
              position: "absolute",
              bottom: "6px",
              right: "6px",
              background: "rgba(15, 23, 42, 0.75)",
              backdropFilter: "blur(4px)",
              color: "#ffffff",
              fontSize: "9px",
              fontWeight: 600,
              padding: "2px 7px",
              borderRadius: "4px",
              textTransform: "uppercase",
              letterSpacing: "0.5px",
            }}
          >
            {t("m03.pop.aerialPhoto")}
          </div>
        </div>
      ) : (
        <div
          style={{
            position: "relative",
            marginBottom: "12px",
            borderRadius: "12px",
            overflow: "hidden",
            background: "rgba(143, 153, 168, 0.08)",
            border: "1px dashed rgba(143, 153, 168, 0.3)",
            height: "64px",
            display: "flex",
            flexDirection: "column",
            alignItems: "center",
            justifyContent: "center",
            color: "#8a9ba8",
            fontSize: "11px",
            fontWeight: 500,
          }}
        >
          <Icon icon="media" size={18} style={{ marginBottom: "2px", opacity: 0.6 }} />
          <span>{t("m03.thumb.noImage")}</span>
        </div>
      )}

      <div style={{ marginBottom: "8px", borderBottom: "1px solid #e2e8f0" }} />

      {/* Tabel Field Properti */}
      <table style={{ width: "100%", borderCollapse: "collapse" }}>
        <tbody>
          {visibleFields.length === 0 ? (
            <tr>
              <td
                colSpan={2}
                style={{
                  textAlign: "center",
                  padding: "10px 0",
                  fontSize: "12px",
                  color: "#94a3b8",
                  fontStyle: "italic",
                }}
              >
                {t("m03.pop.noFields")}
              </td>
            </tr>
          ) : (
            visibleFields.map((f) => {
              const val = props[f.key];
              const displayVal = formatFieldValue(val, f.unit, f.kind);
              return (
                <tr key={f.key} style={{ borderBottom: "1px solid rgba(0, 0, 0, 0.05)" }}>
                  <td
                    style={{
                      color: "var(--color-slate, #64748b)",
                      fontWeight: 600,
                      padding: "6px 0",
                      fontSize: "12px",
                    }}
                  >
                    {f.label}
                  </td>
                  <td
                    style={{
                      color: "var(--color-ink, #0f172a)",
                      fontWeight: 600,
                      textAlign: "right",
                      fontFamily: "var(--font-sf-pro-text, sans-serif)",
                      padding: "6px 0",
                      fontSize: "13px",
                    }}
                  >
                    {displayVal}
                  </td>
                </tr>
              );
            })
          )}
        </tbody>
      </table>
    </div>
  );
};
