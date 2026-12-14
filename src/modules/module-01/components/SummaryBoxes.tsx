import { useEffect, useState, type FC } from "react";
import { useI18n } from "../../../lib/i18n";
import type { ProjectImageStats } from "../projectCommands";
import type { QualityStats } from "../qualityStats";
import type { SessionStats } from "../sessionStats";
import { formatRelativeDays, formatTimestamp } from "../sessionStats";

interface SummaryBoxesProps {
  projectName: string;
  projectDescription: string | null;
  /** ISO timestamp of when the project was created. */
  projectCreatedAt: string;
  stats: SessionStats;
  sessionStatus: "loading" | "unavailable" | "ready";
  imageStats: ProjectImageStats | undefined;
  qualityStats: QualityStats | undefined;
}

interface SummaryTileProps {
  label: string;
  value: string;
  subtext: string;
}

const SummaryTile: FC<SummaryTileProps> = ({ label, value, subtext }) => (
  <div className="m1-summary-card">
    <span className="m1-summary-card__label">{label}</span>
    <span className="m1-summary-card__value m1-tabular" title={value}>
      {value}
    </span>
    <span className="m1-summary-card__subtext m1-tabular">{subtext}</span>
  </div>
);

export const SummaryBoxes: FC<SummaryBoxesProps> = ({
  projectName,
  projectDescription,
  projectCreatedAt,
  stats,
  sessionStatus,
  imageStats,
  qualityStats,
}) => {
  const { t, formatNumber } = useI18n();
  // Held in state (refreshed every minute) so "Today" / "N days ago" stay correct
  // across midnight while render stays pure.
  const [nowMs, setNowMs] = useState(() => Date.now());
  useEffect(() => {
    const id = setInterval(() => setNowMs(Date.now()), 60_000);
    return () => clearInterval(id);
  }, []);
  const hasSessions = stats.totalSessions > 0;
  const sessionStatusLabel =
    sessionStatus === "loading"
      ? t("m01.summary.sessionsLoading")
      : t("m01.summary.sessionsUnavailable");
  const imageCount = imageStats?.imageCount;
  const averageSharpness = imageStats?.averageSharpness;
  const quality = sessionStatus === "ready" ? qualityStats : undefined;
  const formatScore = (score: number) => formatNumber(score, { maximumFractionDigits: 2 });
  const sharpnessRange =
    quality && quality.minSharpness !== null && quality.maxSharpness !== null
      ? t("m01.summary.sharpnessRange", {
          min: formatScore(quality.minSharpness),
          max: formatScore(quality.maxSharpness),
        })
      : undefined;
  let exposureSubtext: string;
  if (sessionStatus !== "ready") exposureSubtext = sessionStatusLabel;
  else if (!quality) exposureSubtext = t("m01.summary.exposureUnavailable");
  else if (quality.total === 0) exposureSubtext = t("m01.stats.noImages");
  else if (quality.unassessed > 0) {
    exposureSubtext = t("m01.summary.exposureBreakdownPending", {
      over: quality.over,
      under: quality.under,
      pending: quality.unassessed,
    });
  } else {
    exposureSubtext = t("m01.summary.exposureBreakdown", {
      over: quality.over,
      under: quality.under,
    });
  }

  return (
    <>
      <div className="m1-summary-head">
        <h2 className="m1-summary-head__name">{projectName}</h2>
        <span className="m1-summary-head__desc">
          {projectDescription?.trim() ? projectDescription : t("m01.summary.noDescription")}
        </span>
      </div>

      <div className="m1-summary-grid" role="region" aria-label={t("m01.summary.ariaLabel")}>
        <SummaryTile
          label={t("m01.summary.totalSessions")}
          value={sessionStatus !== "ready" ? "—" : String(stats.totalSessions)}
          subtext={
            sessionStatus !== "ready"
              ? sessionStatusLabel
              : hasSessions
                ? t("m01.summary.activeArchived", {
                    active: stats.activeCount,
                    archived: stats.archivedCount,
                  })
                : t("m01.summary.noSessionsRecorded")
          }
        />
        <SummaryTile
          label={t("m01.summary.totalImages")}
          value={imageCount === undefined ? "—" : String(imageCount)}
          subtext={
            imageCount === undefined
              ? t("m01.summary.imageCountUnavailable")
              : t("m01.summary.imagesLinked", { count: imageCount })
          }
        />
        <SummaryTile
          label={t("m01.summary.averageSharpness")}
          value={averageSharpness == null ? "—" : formatScore(averageSharpness)}
          subtext={
            imageStats === undefined
              ? t("m01.summary.sharpnessUnavailable")
              : averageSharpness === null
                ? t("m01.summary.noSharpnessScores")
                : (sharpnessRange ?? t("m01.summary.sharpnessAverageHint"))
          }
        />
        <SummaryTile
          label={t("m01.summary.normalExposure")}
          value={quality && quality.total > 0 ? `${quality.normal} / ${quality.total}` : "—"}
          subtext={exposureSubtext}
        />
        <SummaryTile
          label={t("m01.summary.timeRange")}
          value={hasSessions && sessionStatus === "ready" ? stats.durationLabel : "—"}
          subtext={
            sessionStatus !== "ready"
              ? sessionStatusLabel
              : hasSessions
                ? stats.periodLabel
                : t("m01.stats.noSessions")
          }
        />
        <SummaryTile
          label={t("m01.summary.lastActivity")}
          value={sessionStatus !== "ready" ? "—" : stats.latestActivityDateLabel}
          subtext={
            sessionStatus !== "ready"
              ? sessionStatusLabel
              : stats.latestSession
                ? `${stats.latestActivityTimeLabel} · ${stats.latestSession.name}`
                : t("m01.summary.noActivity")
          }
        />
        <SummaryTile
          label={t("m01.fact.createdAt")}
          value={formatTimestamp(projectCreatedAt)}
          subtext={formatRelativeDays(projectCreatedAt, nowMs)}
        />
      </div>
    </>
  );
};
