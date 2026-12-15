import { Button, Callout, Checkbox, Intent, Spinner, Tag } from "@blueprintjs/core";

import type { Session } from "../../module-01/sessionCommands";
import { useAerialFrameUrl } from "../hooks/useAerialFrameUrl";
import type {
  MultiPeriodReport,
  MultiPeriodSnapshot,
  TimelineStepSummary,
} from "../types/temporal";
import {
  LEVEL_INTENT,
  LEVEL_LABEL,
  fileName,
  formatCaptureMeta,
  formatDateLabel,
  formatSignedPp,
  formatSourceBadge,
} from "../utils/formatters";
import { useI18n } from "../../../lib/i18n";

function MultiPeriodFrameCard({
  snapshot,
  index,
}: {
  snapshot: MultiPeriodSnapshot;
  index: number;
}) {
  const { t } = useI18n();
  const frame = useAerialFrameUrl(snapshot.observation.filePath);

  return (
    <figure className="m10-frame-card">
      <div className="m10-frame-card__head">
        <span className="m10-frame-card__role">
          P{index + 1} · {snapshot.sessionName}
        </span>
        <Tag minimal round intent={Intent.PRIMARY}>
          {snapshot.coveragePercent.toFixed(1)}%
        </Tag>
      </div>
      <div className="m10-frame-card__viewport">
        {frame.url ? (
          <img
            src={frame.url}
            alt={`${snapshot.sessionName} (${snapshot.date})`}
            className="m10-frame-card__img"
          />
        ) : frame.failed ? (
          <span className="m10-frame-placeholder">{t("m10.vis.unavailable")}</span>
        ) : (
          <Spinner size={20} />
        )}
      </div>
      <figcaption className="m10-frame-card__caption">
        <strong>{formatDateLabel(snapshot.date)}</strong> ·{" "}
        <span title={snapshot.observation.filePath}>{fileName(snapshot.observation.filePath)}</span>
        <div className="m10-frame-card__meta">
          {formatCaptureMeta(snapshot.observation)} · {formatSourceBadge(snapshot.coverageSource)}
        </div>
      </figcaption>
    </figure>
  );
}

export function MultiDateTrajectorySection({
  sessions,
  selectedPeriodIds,
  onTogglePeriod,
  onSelectAllPeriods,
  multiPeriodReport,
  timelineSteps,
}: {
  sessions: Session[];
  selectedPeriodIds: string[];
  onTogglePeriod: (sessionId: string) => void;
  onSelectAllPeriods: () => void;
  multiPeriodReport: MultiPeriodReport | null;
  timelineSteps: TimelineStepSummary[];
}) {
  const { t } = useI18n();
  if (sessions.length < 2) return null;

  const steps = multiPeriodReport ? multiPeriodReport.steps : timelineSteps;
  const periods = multiPeriodReport?.periods ?? [];

  return (
    <section className="m10-panel">
      <div className="m10-panel__head">
        <div>
          <h2 className="m10-panel__title">{t("m10.traj.title")}</h2>
          <p className="m10-panel__subtitle">{t("m10.traj.subtitle")}</p>
        </div>
        <div className="m10-badge-cluster">
          <Tag minimal round intent={Intent.PRIMARY}>
            {t("m10.traj.selectedCount", { count: selectedPeriodIds.length })}
          </Tag>
          {steps.length > 0 && (
            <Tag minimal round>
              {t("m10.traj.intervals", { count: steps.length })}
            </Tag>
          )}
          <Button
            small
            minimal
            icon="select"
            text={t("m10.traj.selectAll")}
            onClick={onSelectAllPeriods}
          />
        </div>
      </div>

      <div className="m10-period-picker">
        <span className="m10-field__label">{t("m10.traj.selectPeriods")}</span>
        <div className="m10-period-picker__list">
          {sessions.map((session) => (
            <Checkbox
              key={session.id}
              checked={selectedPeriodIds.includes(session.id)}
              onChange={() => onTogglePeriod(session.id)}
              label={`${session.name} (${session.dateStart?.slice(0, 10) ?? t("m10.cmp.undated")})`}
              className="m10-period-picker__item"
            />
          ))}
        </div>
      </div>

      {selectedPeriodIds.length < 2 && (
        <Callout intent={Intent.WARNING} icon="info-sign" className="m10-callout-spaced">
          {t("m10.traj.needTwo")}
        </Callout>
      )}

      {periods.length >= 2 && (
        <div className="m10-multi-side-wrap">
          <div className="m10-panel__head">
            <div>
              <h3 className="m10-section-title">{t("m10.traj.multiSideTitle")}</h3>
              <p className="m10-section-subtitle">{t("m10.traj.multiSideSubtitle")}</p>
            </div>
            {multiPeriodReport && (
              <Tag
                minimal
                round
                intent={
                  multiPeriodReport.netChangePercent > 0
                    ? Intent.SUCCESS
                    : multiPeriodReport.netChangePercent < 0
                      ? Intent.DANGER
                      : Intent.NONE
                }
              >
                {t("m10.traj.netSummary", {
                  first: formatDateLabel(periods[0].date),
                  last: formatDateLabel(periods[periods.length - 1].date),
                  delta: formatSignedPp(multiPeriodReport.netChangePercent, 2),
                  days: multiPeriodReport.totalIntervalDays,
                })}
              </Tag>
            )}
          </div>
          <div className="m10-multi-side-grid">
            {periods.map((snapshot, idx) => (
              <MultiPeriodFrameCard key={snapshot.sessionId} snapshot={snapshot} index={idx} />
            ))}
          </div>
        </div>
      )}

      {steps.length > 0 && (
        <div className="m10-timeline-list">
          {steps.map((step) => (
            <div
              key={`${step.beforeSessionId}-${step.afterSessionId}`}
              className="m10-timeline-step"
            >
              <div className="m10-timeline-step__dates">
                <strong>
                  {step.beforeSessionName} → {step.afterSessionName}
                </strong>
                <span>
                  {formatDateLabel(step.beforeDate)} → {formatDateLabel(step.afterDate)} (
                  {t("m10.traj.days", { count: step.intervalDays })}) ·{" "}
                  {formatSourceBadge(step.beforeSource)} → {formatSourceBadge(step.afterSource)}
                </span>
              </div>
              <div className="m10-timeline-step__metrics">
                <span>
                  {step.beforeCoveragePercent.toFixed(1)}% → {step.afterCoveragePercent.toFixed(1)}%
                </span>
                <strong>{formatSignedPp(step.delta, 2)}</strong>
                <Tag minimal round intent={LEVEL_INTENT[step.magnitudeLevel]}>
                  {t(LEVEL_LABEL[step.magnitudeLevel])}
                </Tag>
                {step.significant && (
                  <Tag minimal round intent={Intent.PRIMARY}>
                    {t("m10.traj.significant")}
                  </Tag>
                )}
              </div>
            </div>
          ))}
        </div>
      )}
    </section>
  );
}
