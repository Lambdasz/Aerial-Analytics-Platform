import { useMemo } from "react";
import {
  Button,
  Callout,
  HTMLSelect,
  HTMLTable,
  Intent,
  NonIdealState,
  Spinner,
  Tag,
} from "@blueprintjs/core";

import type { Session } from "../module-01/sessionCommands";
import { ComparisonHistorySection } from "./components/ComparisonHistorySection";
import { KpiSummaryGrid } from "./components/KpiSummaryGrid";
import { MultiDateTrajectorySection } from "./components/MultiDateTrajectorySection";
import { PluginIntegrationBar } from "./components/PluginIntegrationBar";
import { TemporalChangeMap } from "./components/TemporalChangeMap";
import { VisualComparisonViewer } from "./components/VisualComparisonViewer";
import { ZoneBreakdownSection } from "./components/ZoneBreakdownSection";
import { useTemporalComparison } from "./hooks/useTemporalComparison";
import {
  LEVEL_INTENT,
  LEVEL_LABEL,
  comparabilityBadge,
  fileName,
  formatMaskSource,
  openPlatformModule,
  skipReasonText,
} from "./utils/formatters";
import { useI18n } from "../../lib/i18n";
import { Rich } from "../../lib/i18n/Rich";

export function TemporalComparePanel({
  projectId,
  sessions,
}: {
  projectId: string;
  sessions: Session[];
}) {
  const { t } = useI18n();
  const {
    selectableSessions,
    beforeId,
    afterId,
    setBeforeOverride,
    setAfterOverride,
    swapSessions,
    selectedPeriodIds,
    togglePeriodSelection,
    selectAllPeriods,
    multiPeriodReport,
    threshold,
    setThreshold,
    minAreaM2,
    setMinAreaM2,
    triggerAnalyze,
    hasDistinctPair,
    isRunning,
    report,
    compareError,
    pluginStatus,
    history,
    timelineSteps,
    spatial,
    spatialError,
    isDetecting,
    handleDetectSpatial,
    isExporting,
    exportNotice,
    clearExportNotice,
    handleExportComparison,
    handleExportReportHtml,
    handleExportCsv,
  } = useTemporalComparison(projectId, sessions);

  const maxLocationMagnitude = useMemo(() => {
    if (!report || report.locationMagnitudes.length === 0) return 100;
    const peak = Math.max(
      ...report.locationMagnitudes.map((entry) => entry.magnitude),
      report.significanceThreshold,
    );
    return Math.min(100, Math.max(20, Math.ceil(peak / 10) * 10));
  }, [report]);

  if (selectableSessions.length < 2) {
    return (
      <section className="m10-panel">
        <div className="m10-panel__head">
          <div>
            <h2 className="m10-panel__title">{t("m10.cmp.sessionTitle")}</h2>
            <p className="m10-panel__subtitle">{t("m10.cmp.sessionSubtitle")}</p>
          </div>
        </div>
        <NonIdealState
          className="m10-compare-empty"
          icon="comparison"
          title={t("m10.cmp.needTwoTitle")}
          description={t("m10.cmp.needTwoDescription")}
          action={
            <Button
              intent={Intent.PRIMARY}
              icon="folder-open"
              text={t("m10.page.openManager")}
              onClick={() => openPlatformModule("module-01")}
            />
          }
        />
      </section>
    );
  }

  return (
    <div className="m10-stack">
      <section className="m10-panel">
        <div className="m10-panel__head">
          <div>
            <h2 className="m10-panel__title">{t("m10.cmp.title")}</h2>
            <p className="m10-panel__subtitle">{t("m10.cmp.subtitle")}</p>
          </div>
          {report && (
            <div className="m10-badge-cluster">
              <Tag
                minimal
                round
                intent={comparabilityBadge(report.spatialComparability).intent}
                icon="geolocation"
              >
                {comparabilityBadge(report.spatialComparability).label}
              </Tag>
              <Tag minimal round icon="calendar">
                {t("m10.cmp.daySpan", { count: report.intervalDays })}
              </Tag>
            </div>
          )}
        </div>

        <PluginIntegrationBar pluginStatus={pluginStatus} />

        <div className="m10-controls-bar">
          <div className="m10-field">
            <span className="m10-field__label">{t("m10.cmp.baseline")}</span>
            <HTMLSelect
              fill
              aria-label={t("m10.cmp.baselineLabel")}
              value={beforeId}
              onChange={(event) => {
                setBeforeOverride(event.currentTarget.value);
                clearExportNotice();
              }}
              options={selectableSessions.map((session) => ({
                label: `${session.name} (${session.dateStart?.slice(0, 10) ?? t("m10.cmp.undated")})`,
                value: session.id,
              }))}
            />
          </div>

          <div className="m10-controls-bar__actions">
            <Button
              minimal
              icon="swap-horizontal"
              aria-label={t("m10.cmp.swapLabel")}
              title={t("m10.cmp.swap")}
              disabled={!hasDistinctPair}
              onClick={swapSessions}
            />
          </div>

          <div className="m10-field">
            <span className="m10-field__label">{t("m10.cmp.target")}</span>
            <HTMLSelect
              fill
              aria-label={t("m10.cmp.targetLabel")}
              value={afterId}
              onChange={(event) => {
                setAfterOverride(event.currentTarget.value);
                clearExportNotice();
              }}
              options={selectableSessions.map((session) => ({
                label: `${session.name} (${session.dateStart?.slice(0, 10) ?? t("m10.cmp.undated")})`,
                value: session.id,
              }))}
            />
          </div>

          <div className="m10-field m10-field--compact">
            <span className="m10-field__label">{t("m10.cmp.threshold")}</span>
            <HTMLSelect
              fill
              aria-label={t("m10.cmp.threshold")}
              value={String(threshold)}
              onChange={(event) => setThreshold(Number(event.currentTarget.value))}
              options={[
                { label: t("m10.cmp.th5"), value: "5" },
                { label: t("m10.cmp.th10"), value: "10" },
                { label: t("m10.cmp.th15"), value: "15" },
                { label: t("m10.cmp.th20"), value: "20" },
                { label: t("m10.cmp.th25"), value: "25" },
              ]}
            />
          </div>

          <div className="m10-controls-bar__actions">
            <Button
              intent={Intent.PRIMARY}
              icon="comparison"
              text={t("m10.cmp.analyze")}
              loading={isRunning}
              disabled={!hasDistinctPair}
              onClick={triggerAnalyze}
            />
          </div>
        </div>

        {!hasDistinctPair && (
          <Callout
            intent={Intent.WARNING}
            icon="info-sign"
            title={t("m10.cmp.distinctTitle")}
            className="m10-callout-spaced"
          >
            {t("m10.cmp.distinctBody")}
          </Callout>
        )}

        {compareError && (
          <Callout
            intent={Intent.DANGER}
            icon="error"
            title={t("m10.cmp.failedTitle")}
            className="m10-callout-spaced"
          >
            {compareError}
          </Callout>
        )}

        {isRunning && !report && (
          <div className="m10-loading">
            <Spinner size={20} />
            <span>{t("m10.cmp.evaluating")}</span>
          </div>
        )}

        {report && (
          <div className="m10-report-body">
            {report.spatialComparability.status === "disjoint" && (
              <Callout
                intent={Intent.WARNING}
                icon="warning-sign"
                title={t("m10.cmp.mismatchTitle")}
              >
                <Rich
                  text={t("m10.cmp.mismatchBody")}
                  values={{
                    distance: (
                      <strong>
                        {(report.spatialComparability.distanceM / 1000).toFixed(2)} km
                      </strong>
                    ),
                  }}
                />
              </Callout>
            )}

            {report.skippedImages.length > 0 && (
              <Callout
                intent={Intent.WARNING}
                icon="warning-sign"
                title={t("m10.cmp.skippedTitle", { count: report.skippedImages.length })}
              >
                {t("m10.cmp.skippedBody")}{" "}
                {report.skippedImages
                  .slice(0, 4)
                  .map((item) => `${fileName(item.filePath)} (${skipReasonText(item.reason)})`)
                  .join(", ")}
                {report.skippedImages.length > 4 ? "…" : "."}
              </Callout>
            )}

            <KpiSummaryGrid report={report} />

            <VisualComparisonViewer
              before={report.before}
              after={report.after}
              beforeCoveragePercent={report.beforeCoverage.coveragePercent}
              afterCoveragePercent={report.afterCoverage.coveragePercent}
            />

            <div className="m10-summary-card">
              <div className="m10-summary-card__head">
                <span className="m10-section-title">{t("m10.summary.title")}</span>
                <div className="m10-badge-cluster">
                  <Tag minimal round>
                    {t("m10.summary.module11")} {report.module11Payload.integrationStatus}
                  </Tag>
                </div>
              </div>
              <div className="m10-summary-card__lines">
                {report.summary.vegetationChange && (
                  <p className="m10-summary-card__line">{report.summary.vegetationChange}</p>
                )}
                {report.summary.landCoverChanges.map((line) => (
                  <p key={line} className="m10-summary-card__line">
                    {line}
                  </p>
                ))}
                {report.summary.treeCountChanges.map((line) => (
                  <p key={line} className="m10-summary-card__line">
                    {line}
                  </p>
                ))}
              </div>
              <div className="m10-summary-card__plugins">
                <span className="m10-field__label">{t("m10.summary.contributing")}</span>
                {report.contributingPlugins.length > 0 ? (
                  <div className="m10-badge-cluster">
                    {report.contributingPlugins.map((pid) => (
                      <Tag key={pid} minimal round intent={Intent.PRIMARY}>
                        {pid}
                      </Tag>
                    ))}
                  </div>
                ) : (
                  <span className="m10-helper-note">{t("m10.summary.noPlugins")}</span>
                )}
              </div>
            </div>
          </div>
        )}
      </section>

      {report && (
        <ZoneBreakdownSection report={report} maxLocationMagnitude={maxLocationMagnitude} />
      )}

      <section className="m10-panel">
        <div className="m10-panel__head">
          <div>
            <h2 className="m10-panel__title">{t("m10.sp.title")}</h2>
            <p className="m10-panel__subtitle">{t("m10.sp.subtitle")}</p>
          </div>
          {spatial && (
            <Button
              small
              intent={Intent.PRIMARY}
              icon="map"
              text={t("m10.sp.openMap")}
              onClick={() => openPlatformModule("module-03")}
            />
          )}
        </div>

        <div className="m10-controls-bar">
          <div className="m10-field m10-field--compact">
            <span className="m10-field__label">{t("m10.sp.minArea")}</span>
            <HTMLSelect
              fill
              aria-label={t("m10.sp.minAreaLabel")}
              value={String(minAreaM2)}
              onChange={(event) => setMinAreaM2(Number(event.currentTarget.value))}
              options={[
                { label: t("m10.sp.a1"), value: "1" },
                { label: t("m10.sp.a2"), value: "2" },
                { label: t("m10.sp.a5"), value: "5" },
                { label: t("m10.sp.a10"), value: "10" },
                { label: t("m10.sp.a25"), value: "25" },
                { label: t("m10.sp.a50"), value: "50" },
              ]}
            />
          </div>

          <div className="m10-controls-bar__actions">
            <Button
              icon="map-marker"
              intent={Intent.PRIMARY}
              text={t("m10.sp.detect")}
              loading={isDetecting}
              disabled={!hasDistinctPair}
              onClick={() => void handleDetectSpatial()}
            />
          </div>
        </div>

        {spatialError && (
          <Callout
            intent={Intent.DANGER}
            icon="error"
            title={t("m10.sp.failedTitle")}
            className="m10-callout-spaced"
          >
            {spatialError}
          </Callout>
        )}

        {spatial && (
          <div className="m10-spatial-results">
            <div className="m10-kpi-grid m10-kpi-grid--three">
              <div className="m10-kpi-card">
                <span className="m10-kpi-card__label">{t("m10.sp.gainArea")}</span>
                <div className="m10-kpi-card__value m10-text-gain">
                  {spatial.gainAreaM2.toFixed(1)} m²
                </div>
                <div className="m10-kpi-card__sub">
                  {t("m10.sp.gainPolygons", {
                    count: spatial.features.filter((f) => f.changeType === "gain").length,
                  })}
                </div>
              </div>

              <div className="m10-kpi-card">
                <span className="m10-kpi-card__label">{t("m10.sp.lossArea")}</span>
                <div className="m10-kpi-card__value m10-text-loss">
                  {spatial.lossAreaM2.toFixed(1)} m²
                </div>
                <div className="m10-kpi-card__sub">
                  {t("m10.sp.lossPolygons", {
                    count: spatial.features.filter((f) => f.changeType === "loss").length,
                  })}
                </div>
              </div>

              <div className="m10-kpi-card">
                <div className="m10-kpi-card__head">
                  <span className="m10-kpi-card__label">{t("m10.sp.footprint")}</span>
                  <Tag minimal round intent={LEVEL_INTENT[spatial.magnitudeLevel]}>
                    {t(LEVEL_LABEL[spatial.magnitudeLevel])}
                  </Tag>
                </div>
                <div className="m10-kpi-card__value">
                  {spatial.changedFractionPercent.toFixed(1)}%
                </div>
                <div className="m10-kpi-card__sub">
                  {t("m10.sp.published")} <strong>{spatial.layerName}</strong>
                </div>
                <div className="m10-kpi-card__foot">
                  {t("m10.sp.maskSource")} {formatMaskSource(spatial.beforeMaskSource)} →{" "}
                  {formatMaskSource(spatial.afterMaskSource)}
                </div>
              </div>
            </div>

            {spatial.features.length > 0 && (
              <div className="m10-subtable-card">
                <div className="m10-panel__head">
                  <h3 className="m10-section-title">{t("m10.sp.featuresTitle")}</h3>
                  <span className="m10-helper-note">
                    {t("m10.sp.filteredArea", {
                      area: spatial.features.reduce((acc, feat) => acc + feat.areaM2, 0).toFixed(1),
                    })}
                  </span>
                </div>
                <div className="m10-table-wrap">
                  <HTMLTable bordered compact striped className="m10-table">
                    <thead>
                      <tr>
                        <th>{t("m10.sp.col.type")}</th>
                        <th>{t("m10.sp.col.area")}</th>
                        <th>{t("m10.sp.col.pixels")}</th>
                        <th>{t("m10.sp.col.bounds")}</th>
                      </tr>
                    </thead>
                    <tbody>
                      {spatial.features.slice(0, 20).map((feat, idx) => (
                        <tr key={`${feat.changeType}-${idx}`}>
                          <td>
                            <Tag
                              minimal
                              round
                              intent={feat.changeType === "gain" ? Intent.SUCCESS : Intent.DANGER}
                            >
                              {feat.changeType === "gain" ? t("m10.map.gain") : t("m10.map.loss")}
                            </Tag>
                          </td>
                          <td>{feat.areaM2.toFixed(1)}</td>
                          <td>{feat.pixels}</td>
                          <td>
                            {feat.bbox[1].toFixed(5)}, {feat.bbox[0].toFixed(5)} →{" "}
                            {feat.bbox[3].toFixed(5)}, {feat.bbox[2].toFixed(5)}
                          </td>
                        </tr>
                      ))}
                    </tbody>
                  </HTMLTable>
                </div>
              </div>
            )}

            {spatial.geojson.features.length === 0 && (
              <Callout
                intent={Intent.SUCCESS}
                icon="tick-circle"
                title={t("m10.sp.noPatchesTitle")}
              >
                {t("m10.sp.noPatches", { area: minAreaM2 })}
              </Callout>
            )}
          </div>
        )}

        <div className="m10-spatial-results">
          <TemporalChangeMap
            before={report?.before ?? null}
            after={report?.after ?? null}
            spatial={spatial}
          />
        </div>
      </section>

      <MultiDateTrajectorySection
        sessions={selectableSessions}
        selectedPeriodIds={selectedPeriodIds}
        onTogglePeriod={togglePeriodSelection}
        onSelectAllPeriods={selectAllPeriods}
        multiPeriodReport={multiPeriodReport}
        timelineSteps={timelineSteps}
      />

      <ComparisonHistorySection
        report={report}
        history={history}
        isExporting={isExporting}
        exportNotice={exportNotice}
        onExportReportHtml={(id) => void handleExportReportHtml(id)}
        onExportCsv={(id) => void handleExportCsv(id)}
        onExportComparison={(id) => void handleExportComparison(id)}
      />
    </div>
  );
}
