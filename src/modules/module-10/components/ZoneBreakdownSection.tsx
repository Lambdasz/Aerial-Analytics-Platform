import { HTMLTable, Intent, Tag } from "@blueprintjs/core";

import type { SessionComparisonReport } from "../types/temporal";
import {
  DIRECTION_LABEL,
  LEVEL_INTENT,
  LEVEL_LABEL,
  TREE_DIRECTION_LABEL,
  formatDensityDelta,
  formatDensityUnit,
  formatSignedPp,
} from "../utils/formatters";

export function ZoneBreakdownSection({
  report,
  maxLocationMagnitude,
}: {
  report: SessionComparisonReport;
  maxLocationMagnitude: number;
}) {
  const density = report.treeDensityComparison;

  return (
    <section className="m10-panel">
      <div className="m10-panel__head">
        <div>
          <h2 className="m10-panel__title">Change Analysis &amp; Zone Breakdown</h2>
          <p className="m10-panel__subtitle">
            Per-plot and regional change magnitudes evaluated against the{" "}
            {report.significanceThreshold.toFixed(0)} pp significance threshold.
          </p>
        </div>
        <div className="m10-badge-cluster">
          <Tag minimal round intent={Intent.DANGER}>
            {report.locationMagnitudes.filter((item) => item.significant).length} significant
          </Tag>
          <Tag minimal round>
            {report.locationMagnitudes.length} matched zone(s)
          </Tag>
        </div>
      </div>

      {report.locationMagnitudes.length > 0 && (
        <div className="m10-bars">
          {report.locationMagnitudes.map((entry) => {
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
                    title={`Significance threshold: ${report.significanceThreshold} pp`}
                  />
                </div>
                <div className="m10-bar-row__tag">
                  <Tag minimal round intent={LEVEL_INTENT[entry.level]}>
                    {LEVEL_LABEL[entry.level]}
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
              <th>Zone / Plot</th>
              <th>Before (%)</th>
              <th>After (%)</th>
              <th>Net Change</th>
              <th>Direction</th>
              <th>Severity</th>
              <th>Status</th>
            </tr>
          </thead>
          <tbody>
            {report.locationMagnitudes.map((entry) => (
              <tr key={entry.locationId}>
                <td>
                  <strong>{entry.locationId}</strong>
                </td>
                <td>{entry.before.toFixed(1)}%</td>
                <td>{entry.after.toFixed(1)}%</td>
                <td>{formatSignedPp(entry.change, 2)}</td>
                <td>{DIRECTION_LABEL[entry.direction]}</td>
                <td>
                  <Tag minimal round intent={LEVEL_INTENT[entry.level]}>
                    {LEVEL_LABEL[entry.level]}
                  </Tag>
                </td>
                <td>
                  <Tag minimal round intent={entry.significant ? Intent.PRIMARY : Intent.NONE}>
                    {entry.significant ? "Significant" : "Below threshold"}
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
              <h3 className="m10-section-title">Land Cover Transitions</h3>
              <HTMLTable bordered compact className="m10-table">
                <thead>
                  <tr>
                    <th>Zone</th>
                    <th>Before Class</th>
                    <th>After Class</th>
                    <th>Transition</th>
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
                          {lc.changed ? "Changed" : "Unchanged"}
                        </Tag>
                      </td>
                    </tr>
                  ))}
                </tbody>
              </HTMLTable>
            </div>
          )}

          {report.treeCountAvailable && report.treeCountChanges.length > 0 && (
            <div className="m10-subtable-card">
              <h3 className="m10-section-title">Tree Crown Count Deltas</h3>
              <HTMLTable bordered compact className="m10-table">
                <thead>
                  <tr>
                    <th>Zone</th>
                    <th>Before</th>
                    <th>After</th>
                    <th>Delta (trees)</th>
                    <th>Trend</th>
                  </tr>
                </thead>
                <tbody>
                  {report.treeCountChanges.map((tc) => (
                    <tr key={tc.locationId}>
                      <td>{tc.locationId}</td>
                      <td>{tc.before}</td>
                      <td>{tc.after}</td>
                      <td>
                        {tc.change > 0 ? "+" : ""}
                        {tc.change} trees
                      </td>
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
                          {TREE_DIRECTION_LABEL[tc.direction]}
                        </Tag>
                      </td>
                    </tr>
                  ))}
                </tbody>
              </HTMLTable>

              {density && (
                <p className="m10-helper-note">
                  Tree density ({formatDensityUnit(density.unit)}):{" "}
                  <strong>{density.beforeDensity.toFixed(2)}</strong> →{" "}
                  <strong>{density.afterDensity.toFixed(2)}</strong> (
                  {formatDensityDelta(density.densityDelta, density.unit)}) · Analysed area:{" "}
                  {density.beforeAreaM2.toFixed(0)} m² vs {density.afterAreaM2.toFixed(0)} m²
                  {density.areaDiffers ? " (differs)" : ""}.
                </p>
              )}
            </div>
          )}
        </div>
      )}

      {report.unmatchedLocations.length > 0 && (
        <p className="m10-helper-note">
          Note: {report.unmatchedLocations.length} plot/zone identifier(s) appeared in only one
          period and were excluded from paired delta calculation (
          {report.unmatchedLocations.join(", ")}).
        </p>
      )}
    </section>
  );
}
