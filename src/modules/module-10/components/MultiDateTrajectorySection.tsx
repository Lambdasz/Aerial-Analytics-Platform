import { Tag } from "@blueprintjs/core";

import type { TimelineStepSummary } from "../types/temporal";
import { LEVEL_INTENT, LEVEL_LABEL, formatDateLabel, formatSignedPp } from "../utils/formatters";

export function MultiDateTrajectorySection({
  timelineSteps,
}: {
  timelineSteps: TimelineStepSummary[];
}) {
  if (timelineSteps.length < 2) return null;

  return (
    <section className="m10-panel">
      <div className="m10-panel__head">
        <div>
          <h2 className="m10-panel__title">Multi-Date Trajectory</h2>
          <p className="m10-panel__subtitle">
            Chronological step-by-step progression across all active dated flight sessions in this
            project.
          </p>
        </div>
        <Tag minimal round>
          {timelineSteps.length} sequential intervals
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
                {step.intervalDays}d)
              </span>
            </div>
            <div className="m10-timeline-step__metrics">
              <span>
                {step.beforeCoveragePercent.toFixed(1)}% → {step.afterCoveragePercent.toFixed(1)}%
              </span>
              <strong>{formatSignedPp(step.delta, 2)}</strong>
              <Tag minimal round intent={LEVEL_INTENT[step.magnitudeLevel]}>
                {LEVEL_LABEL[step.magnitudeLevel]}
              </Tag>
            </div>
          </div>
        ))}
      </div>
    </section>
  );
}
