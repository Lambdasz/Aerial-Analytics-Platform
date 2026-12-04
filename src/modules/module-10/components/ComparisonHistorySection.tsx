import { Button, Callout, HTMLTable, Intent, Tag } from "@blueprintjs/core";

import type { ComparisonRecord, SessionComparisonReport } from "../types/temporal";
import {
  LEVEL_INTENT,
  LEVEL_LABEL,
  formatDateLabel,
  formatSignedPp,
  openPlatformModule,
} from "../utils/formatters";

export function ComparisonHistorySection({
  report,
  history,
  isExporting,
  exportNotice,
  onExportComparison,
}: {
  report: SessionComparisonReport | null;
  history: ComparisonRecord[];
  isExporting: boolean;
  exportNotice: string | null;
  onExportComparison: (comparisonId: string) => void;
}) {
  return (
    <section className="m10-panel">
      <div className="m10-panel__head">
        <div>
          <h2 className="m10-panel__title">Analysis Results &amp; History</h2>
          <p className="m10-panel__subtitle">
            Saved vegetation coverage comparisons are shared with Dashboard &amp; Reporting and can
            be exported as structured JSON reports (including tree counts and density when
            recorded).
          </p>
        </div>
        <div className="m10-badge-cluster">
          {report && (
            <Button
              small
              icon="export"
              text="Export Current Report"
              loading={isExporting}
              onClick={() => onExportComparison(report.comparisonId)}
            />
          )}
          <Button
            small
            intent={Intent.PRIMARY}
            icon="dashboard"
            text="Open Dashboard & Reporting"
            onClick={() => openPlatformModule("module-11")}
          />
        </div>
      </div>

      {exportNotice && (
        <Callout intent={Intent.PRIMARY} icon="document" className="m10-callout-spaced">
          {exportNotice}
        </Callout>
      )}

      {history.length === 0 ? (
        <p className="m10-helper-note">
          No saved comparisons yet for this project. Run a comparison above to record a baseline vs.
          target summary.
        </p>
      ) : (
        <div className="m10-table-wrap">
          <HTMLTable bordered striped className="m10-table">
            <thead>
              <tr>
                <th>Baseline Date</th>
                <th>Target Date</th>
                <th>Span</th>
                <th>Coverage Shift</th>
                <th>Net Delta</th>
                <th>Severity</th>
                <th>Export</th>
              </tr>
            </thead>
            <tbody>
              {history.slice(0, 8).map((row) => (
                <tr key={row.id}>
                  <td>{formatDateLabel(row.beforeDate)}</td>
                  <td>{formatDateLabel(row.afterDate)}</td>
                  <td>{row.intervalDays} days</td>
                  <td>
                    {row.beforeValue.toFixed(1)}% → {row.afterValue.toFixed(1)}%
                  </td>
                  <td>
                    <strong>{formatSignedPp(row.delta, 2)}</strong>
                  </td>
                  <td>
                    <Tag minimal round intent={LEVEL_INTENT[row.magnitudeLevel]}>
                      {LEVEL_LABEL[row.magnitudeLevel]}
                    </Tag>
                  </td>
                  <td>
                    <Button
                      minimal
                      small
                      icon="download"
                      aria-label="Export comparison report"
                      onClick={() => onExportComparison(row.id)}
                    />
                  </td>
                </tr>
              ))}
            </tbody>
          </HTMLTable>
        </div>
      )}
    </section>
  );
}
