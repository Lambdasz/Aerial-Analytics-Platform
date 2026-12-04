import { Tag } from "@blueprintjs/core";

import type { TimelineStepSummary } from "../types/temporal";
import { LEVEL_INTENT, LEVEL_LABEL, formatDateLabel, formatSignedPp } from "../utils/formatters";
import { useI18n } from "../../../lib/i18n";

export function MultiDateTrajectorySection({
  timelineSteps,
}: {
  timelineSteps: TimelineStepSummary[];
}) {
  const { t } = useI18n();
  if (timelineSteps.length < 2) return null;

  return (
    <section className="m10-panel">
      <div className="m10-panel__head">
        <div>
          <h2 className="m10-panel__title">{t("m10.traj.title")}</h2>
          <p className="m10-panel__subtitle">{t("m10.traj.subtitle")}</p>
        </div>
        <Tag minimal round>
          {t("m10.traj.intervals", { count: timelineSteps.length })}
        </Tag>
      </div>

      <div className="m10-timeline-list">
        {timelineSteps.map((step) => (
          <div key={`${step.beforeSessionId}-${step.afterSessionId}`} className="m10-timeline-step">
            <div className="m10-timeline-step__dates">
              <strong>
                {step.beforeSessionName} → {step.afterSessionName}
              </strong>
              <span>
                {formatDateLabel(step.beforeDate)} → {formatDateLabel(step.afterDate)} (
                {t("m10.traj.days", { count: step.intervalDays })})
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
            </div>
          </div>
        ))}
      </div>
    </section>
  );
}
