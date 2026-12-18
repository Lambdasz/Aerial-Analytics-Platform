import { memo, useEffect, useMemo, useRef, useState } from "react";
import { Icon } from "@blueprintjs/core";

import { Bar } from "../../components/charts/bar";
import { M11Select } from "./M11Select";
import type { PlotIndicatorRow } from "./module11Commands";
import { useI18n } from "../../lib/i18n";
import { Rich } from "../../lib/i18n/Rich";

interface PlotComparisonCardProps {
  plotIndicators: PlotIndicatorRow[];
}

function formatIndicatorValue(row: PlotIndicatorRow): string {
  if (row.value !== null) {
    const digits = Math.abs(row.value) >= 100 ? 0 : 2;
    return `${row.value.toFixed(digits)}${row.unit ? ` ${row.unit}` : ""}`;
  }
  return row.textValue ?? "-";
}

/**
 * Interactive Plot Comparison Dashboard (Module 11).
 * Bar chart and indicator matrix sit side-by-side inside a single card, with
 * plot selection isolated in a categorized dropdown popover (Numerik / Label).
 */
export const PlotComparisonCard = memo(function PlotComparisonCard({
  plotIndicators,
}: PlotComparisonCardProps) {
  const { t } = useI18n();
  const allPlots = useMemo(
    () => Array.from(new Set(plotIndicators.map((row) => row.plot))).sort(),
    [plotIndicators],
  );

  const numericIndicators = useMemo(() => {
    const set = new Set<string>();
    for (const row of plotIndicators) {
      if (row.value !== null) set.add(row.indicator);
    }
    return Array.from(set).sort();
  }, [plotIndicators]);

  const allIndicators = useMemo(
    () => Array.from(new Set(plotIndicators.map((row) => row.indicator))).sort(),
    [plotIndicators],
  );

  const [excludedPlots, setExcludedPlots] = useState<string[]>([]);
  const [chosenIndicator, setChosenIndicator] = useState<string>("");
  const [plotMenuOpen, setPlotMenuOpen] = useState(false);
  const plotMenuRef = useRef<HTMLDivElement | null>(null);

  useEffect(() => {
    if (!plotMenuOpen) return;
    const onPointerDown = (event: MouseEvent) => {
      if (plotMenuRef.current && !plotMenuRef.current.contains(event.target as Node)) {
        setPlotMenuOpen(false);
      }
    };
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") setPlotMenuOpen(false);
    };
    window.addEventListener("mousedown", onPointerDown);
    window.addEventListener("keydown", onKeyDown);
    return () => {
      window.removeEventListener("mousedown", onPointerDown);
      window.removeEventListener("keydown", onKeyDown);
    };
  }, [plotMenuOpen]);

  const activePlots = useMemo(
    () => allPlots.filter((plot) => !excludedPlots.includes(plot)),
    [allPlots, excludedPlots],
  );

  const activeIndicator = useMemo(() => {
    if (chosenIndicator && numericIndicators.includes(chosenIndicator)) {
      return chosenIndicator;
    }
    return numericIndicators[0] ?? "";
  }, [chosenIndicator, numericIndicators]);

  const latestByPlotIndicator = useMemo(() => {
    const map = new Map<string, PlotIndicatorRow>();
    for (const row of plotIndicators) {
      map.set(`${row.plot}::${row.indicator}`, row);
    }
    return map;
  }, [plotIndicators]);

  // Split plots into Numerik (has numeric value for the active indicator) vs Label (other/text).
  const { numericPlots, labelPlots } = useMemo(() => {
    const numeric: string[] = [];
    const label: string[] = [];
    for (const plotName of allPlots) {
      const row = activeIndicator
        ? latestByPlotIndicator.get(`${plotName}::${activeIndicator}`)
        : undefined;
      if (row && row.value !== null) {
        numeric.push(plotName);
      } else {
        label.push(plotName);
      }
    }
    return { numericPlots: numeric, labelPlots: label };
  }, [allPlots, activeIndicator, latestByPlotIndicator]);

  const togglePlot = (plotName: string) => {
    setExcludedPlots((prev) =>
      prev.includes(plotName) ? prev.filter((name) => name !== plotName) : [...prev, plotName],
    );
  };

  const chartData = useMemo(() => {
    if (!activeIndicator) return [];
    const points = activePlots
      .map((plotName) => {
        const row = latestByPlotIndicator.get(`${plotName}::${activeIndicator}`);
        if (!row || row.value === null) return null;
        return { label: plotName, value: Number(row.value.toFixed(2)) };
      })
      .filter((item): item is { label: string; value: number } => item !== null);

    if (points.length === 0) return [];
    const maxVal = Math.max(...points.map((point) => point.value));
    return points.map((point) => ({
      ...point,
      color: point.value === maxVal && points.length > 1 ? "var(--success-text)" : "var(--data-1)",
    }));
  }, [activeIndicator, activePlots, latestByPlotIndicator]);

  const activeUnit = useMemo(() => {
    if (!activeIndicator) return null;
    return (
      plotIndicators.find((row) => row.indicator === activeIndicator && row.unit !== null)?.unit ??
      null
    );
  }, [activeIndicator, plotIndicators]);

  return (
    <section className="m11-card m11-card--popover">
      <div className="m11-card__head">
        <div>
          <div className="m11-card__title-group">
            <span className="m11-card__title">{t("m11.pc.title")}</span>
            <span className="m11-pill">
              {t("m11.pc.count", { active: activePlots.length, count: allPlots.length })}
            </span>
          </div>
          <div className="m11-card__sub">{t("m11.pc.subtitle")}</div>
        </div>

        <div style={{ display: "flex", alignItems: "center", gap: 8, flexWrap: "wrap" }}>
          {allPlots.length > 0 && (
            <div className="m11-dropdown" ref={plotMenuRef}>
              <button
                type="button"
                className="m11-dropdown__trigger"
                aria-label={t("m11.pc.pickPlots")}
                aria-haspopup="true"
                aria-expanded={plotMenuOpen}
                onClick={() => setPlotMenuOpen((prev) => !prev)}
              >
                <Icon icon="layers" size={13} className="m11-dropdown__icon" />
                <span className="m11-dropdown__label">
                  {t("m11.pc.menu", { active: activePlots.length, total: allPlots.length })}
                </span>
                <Icon
                  icon="chevron-down"
                  size={13}
                  className={`m11-dropdown__chev${plotMenuOpen ? " m11-dropdown__chev--open" : ""}`}
                />
              </button>

              {plotMenuOpen && (
                <div className="m11-plot-menu">
                  <div className="m11-plot-menu__top">
                    <span style={{ fontSize: 12, color: "var(--text-muted)" }}>
                      {t("m11.pc.shown", { active: activePlots.length, total: allPlots.length })}
                    </span>
                    <div style={{ display: "flex", gap: 4 }}>
                      <button
                        type="button"
                        className="m11-btn m11-btn--ghost"
                        disabled={excludedPlots.length === 0}
                        onClick={() => setExcludedPlots([])}
                      >
                        {t("m09.panel.selectAll")}
                      </button>
                      <button
                        type="button"
                        className="m11-btn m11-btn--ghost"
                        disabled={activePlots.length === 0}
                        onClick={() => setExcludedPlots(allPlots)}
                      >
                        {t("m11.pc.clear")}
                      </button>
                    </div>
                  </div>

                  {numericPlots.length > 0 && (
                    <div className="m11-plot-group">
                      <div className="m11-plot-group__title">{t("m11.pc.numeric")}</div>
                      <div className="m11-plot-checks">
                        {numericPlots.map((plotName) => {
                          const selected = !excludedPlots.includes(plotName);
                          return (
                            <button
                              key={plotName}
                              type="button"
                              className={`m11-plot-check${selected ? " m11-plot-check--checked" : ""}`}
                              aria-pressed={selected}
                              onClick={() => togglePlot(plotName)}
                            >
                              {plotName}
                            </button>
                          );
                        })}
                      </div>
                    </div>
                  )}

                  {labelPlots.length > 0 && (
                    <div className="m11-plot-group">
                      <div className="m11-plot-group__title">{t("m11.pc.label")}</div>
                      <div className="m11-plot-checks">
                        {labelPlots.map((plotName) => {
                          const selected = !excludedPlots.includes(plotName);
                          return (
                            <button
                              key={plotName}
                              type="button"
                              className={`m11-plot-check${selected ? " m11-plot-check--checked" : ""}`}
                              aria-pressed={selected}
                              onClick={() => togglePlot(plotName)}
                            >
                              {plotName}
                            </button>
                          );
                        })}
                      </div>
                    </div>
                  )}
                </div>
              )}
            </div>
          )}

          {numericIndicators.length > 0 && (
            <M11Select
              ariaLabel={t("m11.pc.pickIndicator")}
              icon="chart"
              value={activeIndicator}
              onChange={setChosenIndicator}
              options={numericIndicators.map((indicator) => ({
                value: indicator,
                label: indicator.replace(/_/g, " "),
              }))}
            />
          )}
        </div>
      </div>

      {allPlots.length === 0 ? (
        <div className="m11-empty">
          <div className="m11-empty__title">{t("m11.pc.emptyTitle")}</div>
          <div className="m11-empty__sub">{t("m11.pc.emptyBody")}</div>
        </div>
      ) : activePlots.length === 0 ? (
        <div className="m11-empty">
          <div className="m11-empty__title">{t("m11.pc.noneTitle")}</div>
          <div className="m11-empty__sub">
            <Rich
              text={t("m11.pc.noneBody")}
              values={{ menu: <strong>{t("m11.pc.plotMenu")}</strong> }}
            />
          </div>
        </div>
      ) : (
        <div className="m11-compare-split">
          <div className="m11-compare-chart">
            <div style={{ height: 195, width: "100%", minWidth: 0 }}>
              {chartData.length > 0 ? (
                <Bar data={chartData} />
              ) : (
                <div className="m11-empty">
                  <div className="m11-empty__title">{t("m11.pc.noNumeric")}</div>
                  <div className="m11-empty__sub">{t("m11.pc.noNumericBody")}</div>
                </div>
              )}
            </div>
            {activeIndicator && chartData.length > 0 && (
              <div style={{ fontSize: 11, color: "var(--text-muted)", marginTop: 6 }}>
                <strong>{activeIndicator.replace(/_/g, " ")}</strong>
                {activeUnit ? ` (${activeUnit})` : ""} · {t("m11.pc.greenBar")}
              </div>
            )}
          </div>

          <div className="m11-compare-table-wrap">
            <table className="m11-table">
              <thead>
                <tr>
                  <th>{t("m11.pc.indicator")}</th>
                  {activePlots.map((plotName) => (
                    <th key={plotName}>{plotName}</th>
                  ))}
                </tr>
              </thead>
              <tbody>
                {allIndicators.map((indicator) => (
                  <tr key={indicator}>
                    <td style={{ fontWeight: 500, color: "var(--text)" }}>
                      {indicator.replace(/_/g, " ")}
                    </td>
                    {activePlots.map((plotName) => {
                      const row = latestByPlotIndicator.get(`${plotName}::${indicator}`);
                      return <td key={plotName}>{row ? formatIndicatorValue(row) : "-"}</td>;
                    })}
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        </div>
      )}
    </section>
  );
});
