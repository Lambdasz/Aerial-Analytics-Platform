import { useEffect, useState, type FC } from "react";
import type { ProjectImageStats } from "../projectCommands";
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
}

const sharpnessFormatter = new Intl.NumberFormat("id-ID", { maximumFractionDigits: 2 });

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
}) => {
  // Held in state (refreshed every minute) so "Hari ini" / "N hari yang lalu" stay correct
  // across midnight while render stays pure.
  const [nowMs, setNowMs] = useState(() => Date.now());
  useEffect(() => {
    const id = setInterval(() => setNowMs(Date.now()), 60_000);
    return () => clearInterval(id);
  }, []);
  const hasSessions = stats.totalSessions > 0;
  const sessionStatusLabel =
    sessionStatus === "loading" ? "Memuat sesi…" : "Data sesi belum tersedia";
  const imageCount = imageStats?.imageCount;
  const averageSharpness = imageStats?.averageSharpness;

  return (
    <>
      <div className="m1-summary-head">
        <h2 className="m1-summary-head__name">{projectName}</h2>
        <span className="m1-summary-head__desc">
          {projectDescription?.trim() ? projectDescription : "Belum ada deskripsi proyek"}
        </span>
      </div>

      <div className="m1-summary-grid" role="region" aria-label="Ringkasan data sesi">
        <SummaryTile
          label="Total sesi"
          value={sessionStatus !== "ready" ? "—" : String(stats.totalSessions)}
          subtext={
            sessionStatus !== "ready"
              ? sessionStatusLabel
              : hasSessions
                ? `${stats.activeCount} aktif · ${stats.archivedCount} diarsipkan`
                : "Belum ada sesi tercatat"
          }
        />
        <SummaryTile
          label="Total citra"
          value={imageCount === undefined ? "—" : String(imageCount)}
          subtext={
            imageCount === undefined
              ? "Jumlah citra belum tersedia"
              : `${imageCount} berkas citra terhubung`
          }
        />
        <SummaryTile
          label="Ketajaman rata-rata"
          value={averageSharpness == null ? "—" : sharpnessFormatter.format(averageSharpness)}
          subtext={
            imageStats === undefined
              ? "Ketajaman belum tersedia"
              : averageSharpness === null
                ? "Belum ada skor ketajaman"
                : "Rata-rata skor citra yang telah dinilai"
          }
        />
        <SummaryTile
          label="Rentang waktu"
          value={hasSessions && sessionStatus === "ready" ? stats.durationLabel : "—"}
          subtext={
            sessionStatus !== "ready"
              ? sessionStatusLabel
              : hasSessions
                ? stats.periodLabel
                : "Belum ada sesi"
          }
        />
        <SummaryTile
          label="Aktivitas terakhir"
          value={sessionStatus !== "ready" ? "—" : stats.latestActivityDateLabel}
          subtext={
            sessionStatus !== "ready"
              ? sessionStatusLabel
              : stats.latestSession
                ? `${stats.latestActivityTimeLabel} · ${stats.latestSession.name}`
                : "Belum ada aktivitas"
          }
        />
        <SummaryTile
          label="Dibuat pada"
          value={formatTimestamp(projectCreatedAt)}
          subtext={formatRelativeDays(projectCreatedAt, nowMs)}
        />
      </div>
    </>
  );
};
