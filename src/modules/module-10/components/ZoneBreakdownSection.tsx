import { useState } from "react";
import { HTMLTable, Intent, Switch, Tag } from "@blueprintjs/core";

import type { SessionComparisonReport } from "../types/temporal";
import {
  formatTreeDelta,
  DIRECTION_LABEL,
  LEVEL_INTENT,
  LEVEL_LABEL,
  TREE_DIRECTION_LABEL,
  formatDensityDelta,
  formatDensityUnit,
  formatSignedPp,
} from "../utils/formatters";
import { useI18n } from "../../../lib/i18n";

export function ZoneBreakdownSection({
  report,
  maxLocationMagnitude,
}: {
  report: SessionComparisonReport;
  maxLocationMagnitude: number;
}) {
  const { t } = useI18n();
  const [significantOnly, setSignificantOnly] = useState(false);
  const density = report.treeDensityComparison;
  const visibleMagnitudes = significantOnly
    ? report.locationMagnitudes.filter((entry) => entry.significant)
    : report.locationMagnitudes;
  const transitionEntries = Object.entries(report.landCoverSummary.transitions);

  return (
    <section className="m10-panel">
      <div className="m10-panel__head">
        <div>
          <h2 className="m10-panel__title">{t("m10.zone.title")}</h2>
          <p className="m10-panel__subtitle">
            {t("m10.zone.subtitle", { threshold: report.significanceThreshold.toFixed(0) })} ·{" "}
            {t("m10.zone.severityDist", {
              high: report.magnitudeSummary.highCount,
              medium: report.magnitudeSummary.mediumCount,
              low: report.magnitudeSummary.lowCount,
            })}
          </p>
        </div>
        <div className="m10-badge-cluster">
          <Switch
            checked={significantOnly}
            label={t("m10.zone.significantOnly")}
            onChange={(event) => setSignificantOnly(event.currentTarget.checked)}
            className="m10-inline-switch"
          />
          <Tag minimal round intent={Intent.DANGER}>
            {t("m10.zone.significantCount", {
              count: report.locationMagnitudes.filter((item) => item.significant).length,
            })}
          </Tag>
          <Tag minimal round>
            {t("m10.zone.matched", { count: report.locationMagnitudes.length })}
          </Tag>
        </div>
      </div>

      {visibleMagnitudes.length > 0 && (
        <div className="m10-bars">
          {visibleMagnitudes.map((entry) => {
            const widthPct = Math.min(100, (entry.magnitude / maxLocationMagnitude) * 100);
            const thresholdPct = Math.min(
              100,
              (report.significanceThreshold / maxLocationMagnitude) * 100,
            );
            return (
              <div key={entry.locationId} className="m10-bar-row">
                <div className="m10-bar-row__label" title={entry.locationId}>
                  <span>{entry.locationId}</span>
                  <span className="m10-bar-row__delta">{formatSignedPp(entry.change, 1)}</span>
                </div>
                <div className="m10-bar-row__track">
                  <div
                    className={`m10-bar-row__fill ${
                      entry.significant
                        ? entry.change >= 0
                          ? "m10-bar-row__fill--gain"
                          : "m10-bar-row__fill--loss"
                        : "m10-bar-row__fill--minor"
                    }`}
                    style={{ width: `${widthPct}%` }}
                  />
                  <div
                    className="m10-bar-row__threshold"
                    style={{ left: `${thresholdPct}%` }}
                    title={t("m10.zone.thresholdTitle", {
                      threshold: String(report.significanceThreshold),
                    })}
                  />
                </div>
                <div className="m10-bar-row__tag">
                  <Tag minimal round intent={LEVEL_INTENT[entry.level]}>
                    {t(LEVEL_LABEL[entry.level])}
                  </Tag>
                </div>
              </div>
            );
          })}
        </div>
      )}

      <div className="m10-table-wrap">
        <HTMLTable bordered striped interactive className="m10-table">
          <thead>
            <tr>
              <th>{t("m10.zone.col.zonePlot")}</th>
              <th>{t("m10.zone.col.beforePct")}</th>
              <th>{t("m10.zone.col.afterPct")}</th>
              <th>{t("m10.zone.col.net")}</th>
              <th>{t("m10.zone.col.direction")}</th>
              <th>{t("m10.zone.col.severity")}</th>
              <th>{t("m10.zone.col.status")}</th>
            </tr>
          </thead>
          <tbody>
            {visibleMagnitudes.map((entry) => (
              <tr key={entry.locationId}>
                <td>
                  <strong>{entry.locationId}</strong>
                </td>
                <td>{entry.before.toFixed(1)}%</td>
                <td>{entry.after.toFixed(1)}%</td>
                <td>{formatSignedPp(entry.change, 2)}</td>
                <td>{t(DIRECTION_LABEL[entry.direction])}</td>
                <td>
                  <Tag minimal round intent={LEVEL_INTENT[entry.level]}>
                    {t(LEVEL_LABEL[entry.level])}
                  </Tag>
                </td>
                <td>
                  <Tag minimal round intent={entry.significant ? Intent.PRIMARY : Intent.NONE}>
                    {entry.significant ? t("m10.zone.significant") : t("m10.zone.below")}
                  </Tag>
                </td>
              </tr>
            ))}
          </tbody>
        </HTMLTable>
      </div>

      {(report.landCoverAvailable || report.treeCountAvailable) && (
        <div className="m10-subtables-grid">
          {report.landCoverAvailable && report.landCoverChanges.length > 0 && (
            <div className="m10-subtable-card">
              <h3 className="m10-section-title">{t("m10.zone.lcTitle")}</h3>
              <HTMLTable bordered compact className="m10-table">
                <thead>
                  <tr>
                    <th>{t("m10.zone.col.zone")}</th>
                    <th>{t("m10.zone.col.beforeClass")}</th>
                    <th>{t("m10.zone.col.afterClass")}</th>
                    <th>{t("m10.zone.col.transition")}</th>
                  </tr>
                </thead>
                <tbody>
                  {report.landCoverChanges.map((lc) => (
                    <tr key={lc.locationId}>
                      <td>{lc.locationId}</td>
                      <td>{lc.before}</td>
                      <td>{lc.after}</td>
                      <td>
                        <Tag minimal round intent={lc.changed ? Intent.WARNING : Intent.NONE}>
                          {lc.changed ? t("m10.zone.changed") : t("m10.tree.unchanged")}
                        </Tag>
                      </td>
                    </tr>
                  ))}
                </tbody>
              </HTMLTable>
              {transitionEntries.length > 0 && (
                <div className="m10-transition-matrix">
                  <span className="m10-transition-matrix__label">
                    {t("m10.zone.transitionsTitle")}:
                  </span>
                  <div className="m10-badge-cluster">
                    {transitionEntries.map(([transition, count]) => (
                      <Tag key={transition} minimal round intent={Intent.WARNING}>
                        {transition} ({count})
                      </Tag>
                    ))}
                  </div>
                </div>
              )}
            </div>
          )}

          {report.treeCountAvailable && report.treeCountChanges.length > 0 && (
            <div className="m10-subtable-card">
              <h3 className="m10-section-title">{t("m10.zone.treeTitle")}</h3>
              <HTMLTable bordered compact className="m10-table">
                <thead>
                  <tr>
                    <th>{t("m10.zone.col.zone")}</th>
                    <th>{t("m10.vis.before")}</th>
                    <th>{t("m10.vis.after")}</th>
                    <th>{t("m10.zone.col.delta")}</th>
                    <th>{t("m10.zone.col.trend")}</th>
                  </tr>
                </thead>
                <tbody>
                  {report.treeCountChanges.map((tc) => (
                    <tr key={tc.locationId}>
                      <td>{tc.locationId}</td>
                      <td>{tc.before}</td>
                      <td>{tc.after}</td>
                      <td>{formatTreeDelta(tc.change)}</td>
                      <td>
                        <Tag
                          minimal
                          round
                          intent={
                            tc.direction === "bertambah"
                              ? Intent.SUCCESS
                              : tc.direction === "berkurang"
                                ? Intent.DANGER
                                : Intent.NONE
                          }
                        >
                          {t(TREE_DIRECTION_LABEL[tc.direction])}
                        </Tag>
                      </td>
                    </tr>
                  ))}
                </tbody>
              </HTMLTable>

              {density && (
                <p className="m10-helper-note">
                  {t("m10.zone.density", { unit: formatDensityUnit(density.unit) })}{" "}
                  <strong>{density.beforeDensity.toFixed(2)}</strong> →{" "}
                  <strong>{density.afterDensity.toFixed(2)}</strong> (
                  {formatDensityDelta(density.densityDelta, density.unit)}) ·{" "}
                  {t("m10.zone.analysedArea", {
                    before: density.beforeAreaM2.toFixed(0),
                    after: density.afterAreaM2.toFixed(0),
                  })}
                  {density.areaDiffers ? ` (${t("m10.zone.differs")})` : ""}.
                </p>
              )}
            </div>
          )}
        </div>
      )}

      {report.unmatchedLocations.length > 0 && (
        <p className="m10-helper-note">
          {t("m10.zone.unmatched", {
            count: report.unmatchedLocations.length,
            ids: report.unmatchedLocations.join(", "),
          })}
        </p>
      )}

      <div className="m10-ref-card">
        <span className="m10-ref-card__title">{t("m10.ref.title")}</span>
        <ul className="m10-ref-card__list">
          <li>{t("m10.ref.low")}</li>
          <li>{t("m10.ref.medium")}</li>
          <li>{t("m10.ref.high")}</li>
        </ul>
      </div>
    </section>
  );
}
