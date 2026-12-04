import React, { useMemo } from "react";
import { Icon } from "@blueprintjs/core";
import { LayerPayload } from "../types/map";
import {
  extractLayerClassSwatches,
  groupLayersBySector,
  resolveLayerLegendColor,
} from "../lib/legendUtils";
import "../styles/MapLegend.css";
import { useI18n } from "../../../lib/i18n";

interface MapLegendProps {
  layers: LayerPayload[];
}

export const MapLegend: React.FC<MapLegendProps> = ({ layers }) => {
  const { t } = useI18n();
  const [isOpen, setIsOpen] = React.useState(false);

  // Group by sector
  const groupedLayers = useMemo(() => {
    return groupLayersBySector(layers);
  }, [layers]);

  if (Object.keys(groupedLayers).length === 0) {
    return null;
  }

  const legendContent = (
    <div className={`map-legend-popup-card ${isOpen ? "open" : ""}`}>
      <div
        style={{
          fontSize: "16px",
          fontWeight: 700,
          color: "var(--color-ink)",
          marginBottom: "20px",
          letterSpacing: "-0.3px",
        }}
      >
        {t("m03.legend.title")}
      </div>

      <div className="map-legend-scroll-area">
        {Object.entries(groupedLayers).map(([sector, items], index, array) => (
          <div key={sector} className="map-legend-sector-group">
            <div
              style={{
                fontSize: "11px",
                fontWeight: 600,
                color: "var(--color-slate)",
                textTransform: "uppercase",
                letterSpacing: "0.5px",
                marginBottom: "10px",
                paddingBottom: "4px",
                borderBottom: "1px solid var(--color-hairline-silver)",
              }}
            >
              {t("m03.legend.sector", { sector: sector || t("m03.ctx.general") })}
            </div>
            <ul className="map-legend-list">
              {items.map((layer) => {
                const classSwatches = extractLayerClassSwatches(layer);
                const layerColor = resolveLayerLegendColor(layer);
                return (
                  <li
                    key={layer.layer_id}
                    className="map-legend-item"
                    style={{
                      flexDirection: classSwatches.length > 0 ? "column" : "row",
                      alignItems: classSwatches.length > 0 ? "flex-start" : "center",
                    }}
                  >
                    <div style={{ display: "flex", alignItems: "center", gap: "10px" }}>
                      <span
                        className="map-legend-color-box"
                        style={{ backgroundColor: layerColor }}
                      />
                      <span className="map-legend-label">{layer.layer_name}</span>
                    </div>
                    {classSwatches.length > 0 && (
                      <div
                        style={{
                          display: "flex",
                          flexWrap: "wrap",
                          gap: "6px 12px",
                          paddingLeft: "24px",
                          marginTop: "6px",
                        }}
                      >
                        {classSwatches.map((swatch) => (
                          <div
                            key={`${layer.layer_id}-${swatch.label}-${swatch.color}`}
                            style={{
                              display: "inline-flex",
                              alignItems: "center",
                              gap: "6px",
                              fontSize: "11px",
                              color: "var(--color-slate)",
                            }}
                          >
                            <span
                              style={{
                                width: "10px",
                                height: "10px",
                                borderRadius: "3px",
                                backgroundColor: swatch.color,
                                opacity: Math.max(0.45, swatch.fillOpacity),
                                border: `1px solid ${swatch.color}`,
                              }}
                            />
                            <span>{swatch.label}</span>
                          </div>
                        ))}
                      </div>
                    )}
                  </li>
                );
              })}
            </ul>
            {index < array.length - 1 && (
              <div style={{ height: "16px" }} /> /* Spacer between sectors instead of lines */
            )}
          </div>
        ))}
      </div>
    </div>
  );

  return (
    <div className="map-legend-container">
      {isOpen && legendContent}

      <div
        role="button"
        tabIndex={0}
        className="map-legend-button apple-button-hover"
        style={{ outline: "none" }}
        onClick={() => setIsOpen(!isOpen)}
        onKeyDown={(e) => {
          if (e.key === "Enter" || e.key === " ") {
            e.preventDefault();
            setIsOpen(!isOpen);
          }
        }}
      >
        <Icon icon="properties" size={16} />
        <span>{t("m03.legend.button")}</span>
      </div>
    </div>
  );
};
