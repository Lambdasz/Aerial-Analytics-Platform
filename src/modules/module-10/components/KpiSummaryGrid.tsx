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
import { useI18n } from "../../../lib/i18n";

export function KpiSummaryGrid({ report }: { report: SessionComparisonReport }) {
  const { t } = useI18n();
  const density = report.treeDensityComparison;

  return (
    <div className="m10-kpi-grid">
      <div className="m10-kpi-card">
        <div className="m10-kpi-card__head">
          <span className="m10-kpi-card__label">{t("m10.kpi.coverage")}</span>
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
              ? t("m10.kpi.expansion")
              : report.change.change < 0
                ? t("m10.kpi.decline")
                : t("m10.direction.stable")}
          </Tag>
        </div>
        <div className="m10-kpi-card__value">{formatSignedPp(report.change.change)}</div>
        <div className="m10-kpi-card__sub">
          {report.beforeCoverage.coveragePercent.toFixed(1)}% →{" "}
          {report.afterCoverage.coveragePercent.toFixed(1)}%
        </div>
        <div className="m10-kpi-card__foot">
          {t("m10.kpi.source")} {formatSourceBadge(report.beforeCoverageSource)} →{" "}
          {formatSourceBadge(report.afterCoverageSource)}
        </div>
      </div>

      <div className="m10-kpi-card">
        <div className="m10-kpi-card__head">
          <span className="m10-kpi-card__label">{t("m10.kpi.magnitude")}</span>
          <Tag minimal round intent={LEVEL_INTENT[report.magnitudeLevel]}>
            {t("m10.kpi.severity", { level: t(LEVEL_LABEL[report.magnitudeLevel]) })}
          </Tag>
        </div>
        <div className="m10-kpi-card__value">{report.magnitude.toFixed(2)} pp</div>
        <div className="m10-kpi-card__sub">
          {t("m10.kpi.peakMean", {
            peak: report.magnitudeSummary.maxMagnitude.toFixed(1),
            mean: report.magnitudeSummary.meanMagnitude.toFixed(1),
          })}
        </div>
        <div className="m10-kpi-card__foot">
          {t("m10.kpi.thresholdOver", {
            threshold: report.significanceThreshold.toFixed(0),
            count: report.intervalDays,
          })}
        </div>
      </div>

      <div className="m10-kpi-card">
        <div className="m10-kpi-card__head">
          <span className="m10-kpi-card__label">{t("m10.kpi.landCover")}</span>
          <Tag minimal round intent={report.landCoverAvailable ? Intent.PRIMARY : Intent.NONE}>
            {report.landCoverAvailable ? t("m10.kpi.classified") : t("m10.kpi.notRecorded")}
          </Tag>
        </div>
        {report.landCoverAvailable ? (
          <>
            <div className="m10-kpi-card__value">
              {report.landCoverSummary.changedCount} / {report.landCoverSummary.totalLocations}
            </div>
            <div className="m10-kpi-card__sub">
              {report.landCoverSummary.changedCount === 0
                ? t("m10.kpi.dominantStable")
                : t("m10.kpi.zonesShifted", { count: report.landCoverSummary.changedCount })}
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
            <div className="m10-kpi-card__sub">{t("m10.kpi.noLandCover")}</div>
            <div className="m10-kpi-card__foot">
              <Button
                minimal
                small
                intent={Intent.PRIMARY}
                icon="predictive-analysis"
                text={t("m10.kpi.openPlugins")}
                onClick={() => openPlatformModule("module-02")}
              />
            </div>
          </>
        )}
      </div>

      <div className="m10-kpi-card">
        <div className="m10-kpi-card__head">
          <span className="m10-kpi-card__label">{t("m10.kpi.treeCount")}</span>
          <Tag minimal round intent={report.treeCountAvailable ? Intent.PRIMARY : Intent.NONE}>
            {report.treeCountAvailable ? t("m10.kpi.detected") : t("m10.kpi.unavailable")}
          </Tag>
        </div>
        {report.treeCountAvailable ? (
          <>
            <div className="m10-kpi-card__value">
              {formatTreeDelta(report.treeCountSummary.netChange)}
            </div>
            <div className="m10-kpi-card__sub">
              {t("m10.kpi.crowns", {
                before: report.treeCountSummary.totalBefore,
                after: report.treeCountSummary.totalAfter,
              })}
            </div>
            <div className="m10-kpi-card__foot">
              {density ? (
                <span>
                  {t("m10.kpi.density")} {formatDensityDelta(density.densityDelta, density.unit)} (
                  {density.beforeDensity.toFixed(2)} → {density.afterDensity.toFixed(2)}{" "}
                  {formatDensityUnit(density.unit)}
                  {density.areaDiffers ? `, ${t("m10.kpi.areaDiffers")}` : ""})
                </span>
              ) : (
                <span>
                  {t("m10.kpi.gainLossStable", {
                    gain: report.treeCountSummary.increasedCount,
                    loss: report.treeCountSummary.decreasedCount,
                    stable: report.treeCountSummary.unchangedCount,
                  })}
                </span>
              )}
            </div>
          </>
        ) : (
          <>
            <div className="m10-kpi-card__value m10-kpi-card__value--muted">—</div>
            <div className="m10-kpi-card__sub">
              {report.treeCountUnavailableReason ?? t("m10.kpi.noTrees")}
            </div>
            <div className="m10-kpi-card__foot">
              <Button
                minimal
                small
                intent={Intent.PRIMARY}
                icon="tree"
                text={t("m10.kpi.openPlugins")}
                onClick={() => openPlatformModule("module-02")}
              />
            </div>
          </>
        )}
      </div>
    </div>
  );
}
