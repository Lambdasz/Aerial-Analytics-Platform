import { Button, Intent, Tag } from "@blueprintjs/core";

import type { SessionComparisonReport } from "../types/temporal";
import {
  LEVEL_INTENT,
  LEVEL_LABEL,
  formatDensityDelta,
  formatDensityUnit,
  formatSignedPp,
  formatSourceBadge,
  formatTreeDelta,
  openPlatformModule,
} from "../utils/formatters";

export function KpiSummaryGrid({ report }: { report: SessionComparisonReport }) {
  const density = report.treeDensityComparison;

  return (
    <div className="m10-kpi-grid">
      <div className="m10-kpi-card">
        <div className="m10-kpi-card__head">
          <span className="m10-kpi-card__label">Vegetation Coverage</span>
          <Tag
            minimal
            round
            intent={
              report.change.change > 0
                ? Intent.SUCCESS
                : report.change.change < 0
                  ? Intent.DANGER
                  : Intent.NONE
            }
          >
            {report.change.change > 0
              ? "Expansion"
              : report.change.change < 0
                ? "Decline"
                : "Stable"}
          </Tag>
        </div>
        <div className="m10-kpi-card__value">{formatSignedPp(report.change.change)}</div>
        <div className="m10-kpi-card__sub">
          {report.beforeCoverage.coveragePercent.toFixed(1)}% →{" "}
          {report.afterCoverage.coveragePercent.toFixed(1)}%
        </div>
        <div className="m10-kpi-card__foot">
          Source: {formatSourceBadge(report.beforeCoverageSource)} →{" "}
          {formatSourceBadge(report.afterCoverageSource)}
        </div>
      </div>

      <div className="m10-kpi-card">
        <div className="m10-kpi-card__head">
          <span className="m10-kpi-card__label">Change Magnitude</span>
          <Tag minimal round intent={LEVEL_INTENT[report.magnitudeLevel]}>
            {LEVEL_LABEL[report.magnitudeLevel]} Severity
          </Tag>
        </div>
        <div className="m10-kpi-card__value">{report.magnitude.toFixed(2)} pp</div>
        <div className="m10-kpi-card__sub">
          Peak zone: {report.magnitudeSummary.maxMagnitude.toFixed(1)} pp · Mean:{" "}
          {report.magnitudeSummary.meanMagnitude.toFixed(1)} pp
        </div>
        <div className="m10-kpi-card__foot">
          Threshold: ±{report.significanceThreshold.toFixed(0)} pp over {report.intervalDays} days
        </div>
      </div>

      <div className="m10-kpi-card">
        <div className="m10-kpi-card__head">
          <span className="m10-kpi-card__label">Land Cover Changes</span>
          <Tag minimal round intent={report.landCoverAvailable ? Intent.PRIMARY : Intent.NONE}>
            {report.landCoverAvailable ? "Classified" : "Not Recorded"}
          </Tag>
        </div>
        {report.landCoverAvailable ? (
          <>
            <div className="m10-kpi-card__value">
              {report.landCoverSummary.changedCount} / {report.landCoverSummary.totalLocations}
            </div>
            <div className="m10-kpi-card__sub">
              {report.landCoverSummary.changedCount === 0
                ? "Dominant class remained stable"
                : `${report.landCoverSummary.changedCount} zone(s) shifted dominant class`}
            </div>
            <div className="m10-kpi-card__foot">
              {Object.entries(report.landCoverSummary.transitions)
                .slice(0, 2)
                .map(([transition, count]) => `${transition} (${count})`)
                .join(" · ")}
            </div>
          </>
        ) : (
          <>
            <div className="m10-kpi-card__value m10-kpi-card__value--muted">—</div>
            <div className="m10-kpi-card__sub">
              No land cover classification output recorded for both sessions.
            </div>
            <div className="m10-kpi-card__foot">
              <Button
                minimal
                small
                intent={Intent.PRIMARY}
                icon="predictive-analysis"
                text="Open Plugin System"
                onClick={() => openPlatformModule("module-02")}
              />
            </div>
          </>
        )}
      </div>

      <div className="m10-kpi-card">
        <div className="m10-kpi-card__head">
          <span className="m10-kpi-card__label">Tree Count Changes</span>
          <Tag minimal round intent={report.treeCountAvailable ? Intent.PRIMARY : Intent.NONE}>
            {report.treeCountAvailable ? "Detected" : "Unavailable"}
          </Tag>
        </div>
        {report.treeCountAvailable ? (
          <>
            <div className="m10-kpi-card__value">
              {formatTreeDelta(report.treeCountSummary.netChange)}
            </div>
            <div className="m10-kpi-card__sub">
              {report.treeCountSummary.totalBefore} → {report.treeCountSummary.totalAfter} detected
              crowns
            </div>
            <div className="m10-kpi-card__foot">
              {density ? (
                <span>
                  Density: {formatDensityDelta(density.densityDelta, density.unit)} (
                  {density.beforeDensity.toFixed(2)} → {density.afterDensity.toFixed(2)}{" "}
                  {formatDensityUnit(density.unit)}
                  {density.areaDiffers ? ", area differs" : ""})
                </span>
              ) : (
                <span>
                  {report.treeCountSummary.increasedCount} gain ·{" "}
                  {report.treeCountSummary.decreasedCount} loss ·{" "}
                  {report.treeCountSummary.unchangedCount} stable
                </span>
              )}
            </div>
          </>
        ) : (
          <>
            <div className="m10-kpi-card__value m10-kpi-card__value--muted">—</div>
            <div className="m10-kpi-card__sub">
              {report.treeCountUnavailableReason ??
                "No valid tree detection plugin output recorded for both representative frames."}
            </div>
            <div className="m10-kpi-card__foot">
              <Button
                minimal
                small
                intent={Intent.PRIMARY}
                icon="tree"
                text="Open Plugin System"
                onClick={() => openPlatformModule("module-02")}
              />
            </div>
          </>
        )}
      </div>
    </div>
  );
}
