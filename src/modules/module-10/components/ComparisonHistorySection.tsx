import { Button, Callout, HTMLTable, Intent, Tag } from "@blueprintjs/core";

import type { ComparisonRecord, SessionComparisonReport } from "../types/temporal";
import {
  LEVEL_INTENT,
  LEVEL_LABEL,
  formatDateLabel,
  formatSignedPp,
  openPlatformModule,
} from "../utils/formatters";
import { useI18n } from "../../../lib/i18n";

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
  const { t } = useI18n();
  return (
    <section className="m10-panel">
      <div className="m10-panel__head">
        <div>
          <h2 className="m10-panel__title">{t("m10.hist.title")}</h2>
          <p className="m10-panel__subtitle">{t("m10.hist.subtitle")}</p>
        </div>
        <div className="m10-badge-cluster">
          {report && (
            <Button
              small
              icon="export"
              text={t("m10.hist.exportCurrent")}
              loading={isExporting}
              onClick={() => onExportComparison(report.comparisonId)}
            />
          )}
          <Button
            small
            intent={Intent.PRIMARY}
            icon="dashboard"
            text={t("m10.hist.openDashboard")}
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
        <p className="m10-helper-note">{t("m10.hist.empty")}</p>
      ) : (
        <div className="m10-table-wrap">
          <HTMLTable bordered striped className="m10-table">
            <thead>
              <tr>
                <th>{t("m10.hist.col.baselineDate")}</th>
                <th>{t("m10.hist.col.targetDate")}</th>
                <th>{t("m10.hist.col.span")}</th>
                <th>{t("m10.hist.col.shift")}</th>
                <th>{t("m10.hist.col.net")}</th>
                <th>{t("m10.zone.col.severity")}</th>
                <th>{t("m10.hist.col.export")}</th>
              </tr>
            </thead>
            <tbody>
              {history.slice(0, 8).map((row) => (
                <tr key={row.id}>
                  <td>{formatDateLabel(row.beforeDate)}</td>
                  <td>{formatDateLabel(row.afterDate)}</td>
                  <td>{t("m10.hist.days", { count: row.intervalDays })}</td>
                  <td>
                    {row.beforeValue.toFixed(1)}% → {row.afterValue.toFixed(1)}%
                  </td>
                  <td>
                    <strong>{formatSignedPp(row.delta, 2)}</strong>
                  </td>
                  <td>
                    <Tag minimal round intent={LEVEL_INTENT[row.magnitudeLevel]}>
                      {t(LEVEL_LABEL[row.magnitudeLevel])}
                    </Tag>
                  </td>
                  <td>
                    <Button
                      minimal
                      small
                      icon="download"
                      aria-label={t("m10.hist.exportRow")}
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
