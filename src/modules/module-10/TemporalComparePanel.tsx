import { useMemo } from "react";
import {
  Button,
  Callout,
  HTMLSelect,
  Intent,
  NonIdealState,
  Spinner,
  Tag,
} from "@blueprintjs/core";

import type { Session } from "../module-01/sessionCommands";
import { ComparisonHistorySection } from "./components/ComparisonHistorySection";
import { KpiSummaryGrid } from "./components/KpiSummaryGrid";
import { MultiDateTrajectorySection } from "./components/MultiDateTrajectorySection";
import { TemporalChangeMap } from "./components/TemporalChangeMap";
import { VisualComparisonViewer } from "./components/VisualComparisonViewer";
import { ZoneBreakdownSection } from "./components/ZoneBreakdownSection";
import { useTemporalComparison } from "./hooks/useTemporalComparison";
import {
  LEVEL_INTENT,
  LEVEL_LABEL,
  comparabilityBadge,
  fileName,
  openPlatformModule,
  skipReasonText,
} from "./utils/formatters";

export function TemporalComparePanel({
  projectId,
  sessions,
}: {
  projectId: string;
  sessions: Session[];
}) {
  const {
    selectableSessions,
    beforeId,
    afterId,
    setBeforeOverride,
    setAfterOverride,
    threshold,
    setThreshold,
    minAreaM2,
    setMinAreaM2,
    triggerAnalyze,
    hasDistinctPair,
    isRunning,
    report,
    compareError,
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
            <h2 className="m10-panel__title">Before &amp; After Session Comparison</h2>
            <p className="m10-panel__subtitle">
              Compare aerial survey sessions from two distinct observation dates to quantify
              vegetation, land cover, and tree count changes.
            </p>
          </div>
        </div>
        <NonIdealState
          icon="comparison"
          title="At least two flight sessions required"
          description="Create at least two dated flight sessions with imported aerial imagery to run cross-period change analysis, or inspect intra-session observation dates below."
          action={
            <Button
              intent={Intent.PRIMARY}
              icon="folder-open"
              text="Open Image & Project Manager"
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
            <h2 className="m10-panel__title">Before &amp; After Comparison</h2>
            <p className="m10-panel__subtitle">
              Select baseline and target survey sessions to evaluate vegetation change, land cover
              transitions, tree count deltas, and affected spatial zones.
            </p>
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
                {report.intervalDays} day span
              </Tag>
            </div>
          )}
        </div>

        <div className="m10-controls-bar">
          <div className="m10-field">
            <span className="m10-field__label">Baseline Session (Before)</span>
            <HTMLSelect
              fill
              aria-label="Baseline session"
              value={beforeId}
              onChange={(event) => {
                setBeforeOverride(event.currentTarget.value);
                clearExportNotice();
              }}
              options={selectableSessions.map((session) => ({
                label: `${session.name} (${session.dateStart?.slice(0, 10) ?? "Undated"})`,
                value: session.id,
              }))}
            />
          </div>

          <div className="m10-field">
            <span className="m10-field__label">Target Session (After)</span>
            <HTMLSelect
              fill
              aria-label="Target session"
              value={afterId}
              onChange={(event) => {
                setAfterOverride(event.currentTarget.value);
                clearExportNotice();
              }}
              options={selectableSessions.map((session) => ({
                label: `${session.name} (${session.dateStart?.slice(0, 10) ?? "Undated"})`,
                value: session.id,
              }))}
            />
          </div>

          <div className="m10-field m10-field--compact">
            <span className="m10-field__label">Significance Threshold</span>
            <HTMLSelect
              fill
              aria-label="Significance threshold"
              value={String(threshold)}
              onChange={(event) => setThreshold(Number(event.currentTarget.value))}
              options={[
                { label: "5 pp (Sensitive)", value: "5" },
                { label: "10 pp (Moderate)", value: "10" },
                { label: "15 pp (Standard)", value: "15" },
                { label: "20 pp (Strict)", value: "20" },
                { label: "25 pp (Major only)", value: "25" },
              ]}
            />
          </div>

          <div className="m10-controls-bar__actions">
            <Button
              intent={Intent.PRIMARY}
              icon="comparison"
              text="Analyze Change"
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
            title="Distinct sessions required"
            className="m10-callout-spaced"
          >
            Select two different flight sessions for the Baseline and Target periods.
          </Callout>
        )}

        {compareError && (
          <Callout
            intent={Intent.DANGER}
            icon="error"
            title="Unable to complete temporal comparison"
            className="m10-callout-spaced"
          >
            {compareError}
          </Callout>
        )}

        {isRunning && !report && (
          <div className="m10-loading">
            <Spinner size={20} />
            <span>Evaluating temporal change across sessions...</span>
          </div>
        )}

        {report && (
          <div className="m10-report-body">
            {report.spatialComparability.status === "disjoint" && (
              <Callout
                intent={Intent.WARNING}
                icon="warning-sign"
                title="Spatial Footprint Mismatch"
              >
                The selected baseline and target images were captured{" "}
                <strong>{(report.spatialComparability.distanceM / 1000).toFixed(2)} km</strong>{" "}
                apart. Verify that both sessions cover the same survey area before interpreting
                change metrics.
              </Callout>
            )}

            {report.skippedImages.length > 0 && (
              <Callout
                intent={Intent.WARNING}
                icon="warning-sign"
                title={`${report.skippedImages.length} frame(s) excluded from period grouping`}
              >
                Frames without a valid EXIF capture timestamp or readiness flag are skipped rather
                than assigned a fallback file date:{" "}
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
          </div>
        )}
      </section>

      {report && (
        <ZoneBreakdownSection report={report} maxLocationMagnitude={maxLocationMagnitude} />
      )}

      <section className="m10-panel">
        <div className="m10-panel__head">
          <div>
            <h2 className="m10-panel__title">Affected Areas &amp; Spatial Layer</h2>
            <p className="m10-panel__subtitle">
              Compare georeferenced vegetation masks across both sessions to extract contiguous gain
              and loss polygons and publish them to Map Explorer.
            </p>
          </div>
          {spatial && (
            <Button
              small
              intent={Intent.PRIMARY}
              icon="map"
              text="Open in Map Explorer"
              onClick={() => openPlatformModule("module-03")}
            />
          )}
        </div>

        <div className="m10-controls-bar">
          <div className="m10-field m10-field--compact">
            <span className="m10-field__label">Minimum Polygon Area</span>
            <HTMLSelect
              fill
              aria-label="Minimum polygon area in square meters"
              value={String(minAreaM2)}
              onChange={(event) => setMinAreaM2(Number(event.currentTarget.value))}
              options={[
                { label: "5 m² (Fine detail)", value: "5" },
                { label: "10 m² (Standard)", value: "10" },
                { label: "25 m² (Medium patches)", value: "25" },
                { label: "50 m² (Large zones)", value: "50" },
              ]}
            />
          </div>

          <div className="m10-controls-bar__actions">
            <Button
              icon="map-marker"
              intent={Intent.PRIMARY}
              text="Detect Affected Areas"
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
            title="Spatial area detection could not run"
            className="m10-callout-spaced"
          >
            {spatialError}
          </Callout>
        )}

        {spatial && (
          <div className="m10-spatial-results">
            <div className="m10-kpi-grid m10-kpi-grid--three">
              <div className="m10-kpi-card">
                <span className="m10-kpi-card__label">Vegetation Gain Area</span>
                <div className="m10-kpi-card__value m10-text-gain">
                  {spatial.gainAreaM2.toFixed(1)} m²
                </div>
                <div className="m10-kpi-card__sub">
                  {spatial.features.filter((f) => f.changeType === "gain").length} gain polygon(s)
                </div>
              </div>

              <div className="m10-kpi-card">
                <span className="m10-kpi-card__label">Vegetation Loss Area</span>
                <div className="m10-kpi-card__value m10-text-loss">
                  {spatial.lossAreaM2.toFixed(1)} m²
                </div>
                <div className="m10-kpi-card__sub">
                  {spatial.features.filter((f) => f.changeType === "loss").length} loss polygon(s)
                </div>
              </div>

              <div className="m10-kpi-card">
                <div className="m10-kpi-card__head">
                  <span className="m10-kpi-card__label">Affected Footprint</span>
                  <Tag minimal round intent={LEVEL_INTENT[spatial.magnitudeLevel]}>
                    {LEVEL_LABEL[spatial.magnitudeLevel]}
                  </Tag>
                </div>
                <div className="m10-kpi-card__value">
                  {spatial.changedFractionPercent.toFixed(1)}%
                </div>
                <div className="m10-kpi-card__sub">
                  Published layer: <strong>{spatial.layerName}</strong>
                </div>
              </div>
            </div>

            {spatial.geojson.features.length === 0 && (
              <Callout intent={Intent.SUCCESS} icon="tick-circle" title="No patches above minimum">
                No contiguous gain or loss regions exceeded {minAreaM2} m² across the overlapping
                footprint.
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

      <MultiDateTrajectorySection timelineSteps={timelineSteps} />

      <ComparisonHistorySection
        report={report}
        history={history}
        isExporting={isExporting}
        exportNotice={exportNotice}
        onExportComparison={(id) => void handleExportComparison(id)}
      />
    </div>
  );
}
