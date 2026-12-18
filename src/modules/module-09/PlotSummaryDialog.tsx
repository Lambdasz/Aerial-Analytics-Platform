import { Button, Callout, Dialog, HTMLTable } from "@blueprintjs/core";

import {
  humanizeIndicator,
  indicatorsByPlugin,
  summaryValue,
  visibleSummaryRows,
} from "./plotAnalytics";
import {
  formatArea,
  formatIndicator,
  formatPerimeter,
  type PlotIndicator,
  type PlotRecord,
} from "./plotCommands";
import { useI18n } from "../../lib/i18n";

// Partial application (Week 6): formatter ringkasan dengan formatIndicator sebagai cadangan.
const formatSummary = summaryValue(formatIndicator);

/**
 * Structured summary of one plot (FR-9.7): name, area, perimeter, creation
 * date, and its latest indicators grouped per plugin. A plot without results
 * shows a message instead of an empty table (FR-9.7.2).
 */
export function PlotSummaryDialog({
  plot,
  indicators,
  onClose,
}: {
  plot: PlotRecord | null;
  indicators: readonly PlotIndicator[];
  onClose: () => void;
}) {
  const { t, formatDateTime } = useI18n();
  // map + filter (Week 3): sembunyikan metrik tak bermakna, buang plugin yang jadi kosong.
  const groups = (plot === null ? [] : indicatorsByPlugin(indicators, plot.id))
    .map((group) => ({ ...group, rows: visibleSummaryRows(group.rows) }))
    .filter((group) => group.rows.length > 0);

  return (
    <Dialog
      isOpen={plot !== null}
      onClose={onClose}
      title={t("m09.summary.title", { name: plot?.name ?? "" })}
      style={{ width: 480, borderRadius: 16, background: "var(--surface)" }}
    >
      <div
        className="bp6-dialog-body"
        style={{ maxHeight: 460, overflowY: "auto", padding: "16px 20px" }}
      >
        {plot && (
          <>
            <HTMLTable compact style={{ width: "100%", marginBottom: 14, fontSize: 12 }}>
              <tbody>
                <tr>
                  <td style={{ color: "var(--text-muted)" }}>{t("m01.picker.name")}</td>
                  <td style={{ textAlign: "right", fontWeight: 600 }}>{plot.name}</td>
                </tr>
                <tr>
                  <td style={{ color: "var(--text-muted)" }}>{t("m03.measure.area")}</td>
                  <td style={{ textAlign: "right", fontWeight: 600 }}>
                    {formatArea(plot.areaM2, plot.areaHa)}
                  </td>
                </tr>
                <tr>
                  <td style={{ color: "var(--text-muted)" }}>{t("m03.measure.perimeter")}</td>
                  <td style={{ textAlign: "right", fontWeight: 600 }}>
                    {formatPerimeter(plot.perimeterM)}
                  </td>
                </tr>
                <tr>
                  <td style={{ color: "var(--text-muted)" }}>{t("m03.pop.created")}</td>
                  <td style={{ textAlign: "right" }}>{formatDateTime(plot.createdAt)}</td>
                </tr>
              </tbody>
            </HTMLTable>

            {groups.length === 0 ? (
              <Callout style={{ borderRadius: 10, fontSize: 12 }}>{t("m09.summary.empty")}</Callout>
            ) : (
              groups.map((group) => (
                <div key={group.pluginId} style={{ marginBottom: 14 }}>
                  <div
                    style={{
                      fontSize: 11,
                      fontWeight: 600,
                      color: "var(--text-muted)",
                      marginBottom: 4,
                    }}
                  >
                    {group.pluginId}
                  </div>
                  <HTMLTable compact striped style={{ width: "100%", fontSize: 12 }}>
                    <tbody>
                      {group.rows.map((row) => (
                        <tr key={`${group.pluginId}-${row.indicator}`}>
                          <td style={{ textTransform: "capitalize" }}>
                            {humanizeIndicator(row.indicator)}
                          </td>
                          <td style={{ textAlign: "right", fontVariantNumeric: "tabular-nums" }}>
                            {formatSummary(row)}
                          </td>
                        </tr>
                      ))}
                    </tbody>
                  </HTMLTable>
                </div>
              ))
            )}
          </>
        )}
      </div>
      <div className="bp6-dialog-footer">
        <div className="bp6-dialog-footer-actions">
          <Button
            minimal
            text={t("common.close")}
            onClick={onClose}
            style={{
              borderRadius: 10,
              background: "var(--surface-chip)",
              color: "var(--text-body)",
              fontWeight: 600,
            }}
          />
        </div>
      </div>
    </Dialog>
  );
}
