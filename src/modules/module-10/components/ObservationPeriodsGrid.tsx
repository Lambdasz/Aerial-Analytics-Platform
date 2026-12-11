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
import { getLocale, INTL_TAG, translate, useI18n } from "../../../lib/i18n";
import { Rich } from "../../../lib/i18n/Rich";

function formatPeriodDate(date: string): string {
  const parsed = new Date(`${date.slice(0, 10)}T00:00:00`);
  if (Number.isNaN(parsed.getTime())) return date;
  return parsed.toLocaleDateString(INTL_TAG[getLocale()], {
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
  if (observation.latitude === null || observation.longitude === null)
    return translate("m01.detail.noGps");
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
    ? translate("m10.skip.noTimestamp")
    : translate("m10.skip.notReady");
}

function directionSummary(change: number): string {
  if (change > 0) return translate("m10.obs.expanded");
  if (change < 0) return translate("m10.obs.declined");
  return translate("m10.obs.unchanged");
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
  const { t } = useI18n();
  const hasEnoughPeriods = (periods?.periods.length ?? 0) >= 2;

  return (
    <div className="m10-grid">
      <section className="m10-panel m10-panel--periods" aria-labelledby="m10-periods-heading">
        <div className="m10-panel__head">
          <div>
            <h2 id="m10-periods-heading" className="m10-panel__title">
              {t("m10.obs.title")}
            </h2>
            <p className="m10-panel__subtitle">
              <Rich
                text={t("m10.obs.subtitle")}
                values={{ session: <strong>{selectedSession.name}</strong> }}
              />
            </p>
          </div>
          {periods && (
            <Tag minimal round className="m10-panel__badge">
              {t("m10.obs.dates", { count: periods.periods.length })} ·{" "}
              {t("m10.obs.frames", { count: observationCount })}
            </Tag>
          )}
        </div>

        {loadingAnalysis && !periods ? (
          <div className="m10-loading">
            <Spinner size={20} />
            <span>{t("m10.obs.reading")}</span>
          </div>
        ) : !periods || periods.periods.length === 0 ? (
          <NonIdealState
            icon="calendar"
            title={t("m10.obs.emptyTitle")}
            description={t("m10.obs.emptyDescription")}
          />
        ) : (
          <div className="m10-periods">
            {periods.periods.map((period) => (
              <Card key={period.date} className="m10-period">
                <div className="m10-period__head">
                  <span className="m10-period__date">{formatPeriodDate(period.date)}</span>
                  <Tag minimal round>
                    {t("m10.obs.frames", { count: period.observations.length })}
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
            title={t("m10.obs.excluded", { count: periods.skipped.length })}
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
              {t("m10.obs.spanTitle")}
            </h2>
            <p className="m10-panel__subtitle">{t("m10.obs.spanSubtitle")}</p>
          </div>
        </div>

        {loadingAnalysis && (
          <div className="m10-loading">
            <Spinner size={20} />
            <span>{t("m10.obs.evaluating")}</span>
          </div>
        )}

        {analysisError && !loadingAnalysis && (
          <Callout intent={Intent.DANGER} icon="error" title={t("m10.obs.failed")}>
            <div className="m10-error-body">
              <span>{analysisError}</span>
              <Button small text={t("common.retry")} onClick={onRetry} disabled={loadingAnalysis} />
            </div>
          </Callout>
        )}

        {!loadingAnalysis && !analysisError && periods && !hasEnoughPeriods && (
          <Callout intent={Intent.PRIMARY} icon="info-sign" title={t("m10.obs.singleTitle")}>
            <Rich
              text={t("m10.obs.singleBody")}
              values={{
                session: <strong>{selectedSession.name}</strong>,
                date: periods.periods[0]
                  ? formatPeriodDate(periods.periods[0].date)
                  : t("m10.obs.singleDate"),
                panel: <strong>{t("m10.cmp.title")}</strong>,
              }}
            />
          </Callout>
        )}

        {!loadingAnalysis && !analysisError && report && (
          <>
            <div className="m10-compare">
              {(
                [
                  {
                    label: t("m10.obs.earliest"),
                    observation: report.before,
                    coverage: report.beforeCoverage,
                  },
                  {
                    label: t("m10.obs.latest"),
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
                      {t("m10.obs.pixels", {
                        veg: coverage.vegetationPixels,
                        total: coverage.sampledPixels,
                      })}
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
                {t("m10.obs.interval", { count: report.intervalDays })}
              </span>
            </div>
          </>
        )}
      </section>
    </div>
  );
}
