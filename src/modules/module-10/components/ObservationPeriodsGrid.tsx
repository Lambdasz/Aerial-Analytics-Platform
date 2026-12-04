import {
  Button,
  Callout,
  Card,
  Intent,
  NonIdealState,
  ProgressBar,
  Spinner,
  Tag,
} from "@blueprintjs/core";

import type { Session } from "../../module-01/sessionCommands";
import type {
  ImageObservation,
  ObservationSkipReason,
  SessionObservationPeriods,
  VegetationChangeReport,
} from "../types/temporal";
import { fileName } from "../utils/formatters";

function formatPeriodDate(date: string): string {
  const parsed = new Date(`${date.slice(0, 10)}T00:00:00`);
  if (Number.isNaN(parsed.getTime())) return date;
  return parsed.toLocaleDateString("en-US", {
    weekday: "short",
    day: "numeric",
    month: "long",
    year: "numeric",
  });
}

function formatTime(capturedAt: string): string {
  return capturedAt.slice(11, 16) || "--:--";
}

function formatGps(observation: ImageObservation): string {
  if (observation.latitude === null || observation.longitude === null) return "No GPS";
  return `${observation.latitude.toFixed(5)}, ${observation.longitude.toFixed(5)}`;
}

function formatAltitude(altitudeM: number | null): string {
  return altitudeM === null ? "—" : `${altitudeM.toFixed(1)} m`;
}

function formatDimensions(observation: ImageObservation): string {
  if (observation.width === null || observation.height === null) return "—";
  return `${observation.width}×${observation.height}`;
}

function skipReasonLabel(reason: ObservationSkipReason): string {
  return reason === "missing_capture_time"
    ? "missing EXIF capture timestamp"
    : "marked not ready for analysis";
}

function directionSummary(change: number): string {
  if (change > 0) return "Canopy coverage expanded between dates";
  if (change < 0) return "Canopy coverage declined between dates";
  return "Canopy coverage remained unchanged";
}

export function ObservationPeriodsGrid({
  selectedSession,
  periods,
  report,
  loadingAnalysis,
  analysisError,
  observationCount,
  onRetry,
}: {
  selectedSession: Session;
  periods: SessionObservationPeriods | null;
  report: VegetationChangeReport | null;
  loadingAnalysis: boolean;
  analysisError: string | null;
  observationCount: number;
  onRetry: () => void;
}) {
  const hasEnoughPeriods = (periods?.periods.length ?? 0) >= 2;

  return (
    <div className="m10-grid">
      <section className="m10-panel m10-panel--periods" aria-labelledby="m10-periods-heading">
        <div className="m10-panel__head">
          <div>
            <h2 id="m10-periods-heading" className="m10-panel__title">
              Observation Periods
            </h2>
            <p className="m10-panel__subtitle">
              Frames in <strong>{selectedSession.name}</strong> grouped chronologically by EXIF
              capture date.
            </p>
          </div>
          {periods && (
            <Tag minimal round className="m10-panel__badge">
              {periods.periods.length} date(s) · {observationCount} frame(s)
            </Tag>
          )}
        </div>

        {loadingAnalysis && !periods ? (
          <div className="m10-loading">
            <Spinner size={20} />
            <span>Reading capture timestamps and session metadata...</span>
          </div>
        ) : !periods || periods.periods.length === 0 ? (
          <NonIdealState
            icon="calendar"
            title="No timestamped frames in this session"
            description="This session has no ready frames with an EXIF capture date (DateTimeOriginal)."
          />
        ) : (
          <div className="m10-periods">
            {periods.periods.map((period) => (
              <Card key={period.date} className="m10-period">
                <div className="m10-period__head">
                  <span className="m10-period__date">{formatPeriodDate(period.date)}</span>
                  <Tag minimal round>
                    {period.observations.length} frame(s)
                  </Tag>
                </div>

                <ul className="m10-observations">
                  {period.observations.map((observation) => (
                    <li key={observation.imageId} className="m10-observation">
                      <span className="m10-observation__time">
                        {formatTime(observation.capturedAt)}
                      </span>
                      <span className="m10-observation__file" title={observation.filePath}>
                        {fileName(observation.filePath)}
                      </span>
                      <span className="m10-observation__meta">{formatGps(observation)}</span>
                      <span className="m10-observation__meta">
                        {formatAltitude(observation.altitudeM)}
                      </span>
                      <span className="m10-observation__meta">{formatDimensions(observation)}</span>
                    </li>
                  ))}
                </ul>
              </Card>
            ))}
          </div>
        )}

        {periods && periods.skipped.length > 0 && (
          <Callout
            className="m10-skipped-callout"
            intent={Intent.WARNING}
            icon="warning-sign"
            title={`${periods.skipped.length} frame(s) excluded`}
          >
            <ul className="m10-skipped">
              {periods.skipped.map((skipped) => (
                <li key={skipped.imageId}>
                  <span className="m10-skipped__file" title={skipped.filePath}>
                    {fileName(skipped.filePath)}
                  </span>
                  <span className="m10-skipped__reason">{skipReasonLabel(skipped.reason)}</span>
                </li>
              ))}
            </ul>
          </Callout>
        )}
      </section>

      <section className="m10-panel m10-panel--change" aria-labelledby="m10-change-heading">
        <div className="m10-panel__head">
          <div>
            <h2 id="m10-change-heading" className="m10-panel__title">
              Intra-Session Date Span
            </h2>
            <p className="m10-panel__subtitle">
              Evaluates vegetation shift within a single session whenever its frames span two or
              more capture dates.
            </p>
          </div>
        </div>

        {loadingAnalysis && (
          <div className="m10-loading">
            <Spinner size={20} />
            <span>Evaluating intra-session dates...</span>
          </div>
        )}

        {analysisError && !loadingAnalysis && (
          <Callout intent={Intent.DANGER} icon="error" title="Session inspection failed">
            <div className="m10-error-body">
              <span>{analysisError}</span>
              <Button small text="Retry" onClick={onRetry} disabled={loadingAnalysis} />
            </div>
          </Callout>
        )}

        {!loadingAnalysis && !analysisError && periods && !hasEnoughPeriods && (
          <Callout intent={Intent.PRIMARY} icon="info-sign" title="Single-date flight session">
            All timestamped frames in <strong>{selectedSession.name}</strong> were captured on{" "}
            {periods.periods[0] ? formatPeriodDate(periods.periods[0].date) : "a single date"}. Use
            the <strong>Before &amp; After Comparison</strong> panel above to compare across
            multiple flight sessions.
          </Callout>
        )}

        {!loadingAnalysis && !analysisError && report && (
          <>
            <div className="m10-compare">
              {(
                [
                  {
                    label: "Earliest Capture Date",
                    observation: report.before,
                    coverage: report.beforeCoverage,
                  },
                  {
                    label: "Latest Capture Date",
                    observation: report.after,
                    coverage: report.afterCoverage,
                  },
                ] as const
              ).map(({ label, observation, coverage }) => (
                <Card key={label} className="m10-compare__card">
                  <span className="m10-compare__label">{label}</span>
                  <strong className="m10-compare__date">
                    {formatPeriodDate(observation.capturedAt)}
                  </strong>
                  <span className="m10-compare__file" title={observation.filePath}>
                    {fileName(observation.filePath)}
                  </span>

                  <div className="m10-coverage">
                    <span className="m10-coverage__value">
                      {coverage.coveragePercent.toFixed(1)}%
                    </span>
                    <ProgressBar
                      stripes={false}
                      value={Math.min(1, Math.max(0, coverage.coveragePercent / 100))}
                      intent={coverage.coveragePercent >= 50 ? Intent.SUCCESS : Intent.WARNING}
                    />
                    <span className="m10-coverage__detail">
                      {coverage.vegetationPixels.toLocaleString("en-US")} of{" "}
                      {coverage.sampledPixels.toLocaleString("en-US")} sampled pixels
                    </span>
                  </div>
                </Card>
              ))}
            </div>

            <div className="m10-delta">
              <span className="m10-delta__value">
                {`${report.change.change > 0 ? "+" : ""}${report.change.change.toFixed(1)} pp`}
              </span>
              <span className="m10-delta__label">{directionSummary(report.change.change)}</span>
              <span className="m10-delta__interval">
                Observation interval: {report.intervalDays} day(s)
              </span>
            </div>
          </>
        )}
      </section>
    </div>
  );
}
