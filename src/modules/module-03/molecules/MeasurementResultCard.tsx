import React from "react";
import { Button, Spinner } from "@blueprintjs/core";
import type { MeasurementMetrics, MeasurementMode } from "../types/map";

export type ActiveMeasurementMode = Exclude<MeasurementMode, "off">;

export interface MeasurementResultCardProps {
  mode: ActiveMeasurementMode;
  pointCount: number;
  isLocked: boolean;
  metrics: MeasurementMetrics;
  isCalculating: boolean;
  error: string | null;
  onSelectMode: (mode: ActiveMeasurementMode) => void;
  onToggleLock: () => void;
  onUndo: () => void;
  onClear: () => void;
  onClose: () => void;
}

const formatMeters = (meters: number): string =>
  meters >= 1000
    ? `${(meters / 1000).toLocaleString("id-ID", { maximumFractionDigits: 3 })} km`
    : `${meters.toLocaleString("id-ID", { maximumFractionDigits: 2 })} m`;

const formatSquareMeters = (sqMeters: number): string => {
  const base = `${sqMeters.toLocaleString("id-ID", { maximumFractionDigits: 2 })} m²`;
  if (sqMeters >= 10_000) {
    return `${base} (${(sqMeters / 10_000).toLocaleString("id-ID", { maximumFractionDigits: 3 })} ha)`;
  }
  return base;
};

const MODE_TABS: ReadonlyArray<{ id: ActiveMeasurementMode; label: string }> = [
  { id: "distance", label: "Jarak" },
  { id: "area", label: "Poligon" },
  { id: "rectangle", label: "Kotak" },
];

/**
 * Molecule presentasional untuk panel hasil pengukuran spasial (Jarak / Poligon / Kotak).
 * Tidak mengakses instance Leaflet maupun IPC secara langsung.
 */
export const MeasurementResultCard: React.FC<MeasurementResultCardProps> = ({
  mode,
  pointCount,
  isLocked,
  metrics,
  isCalculating,
  error,
  onSelectMode,
  onToggleLock,
  onUndo,
  onClear,
  onClose,
}) => {
  const minRequired = mode === "area" ? 3 : 2;
  const needsMorePoints = pointCount < minRequired;

  const hintText =
    mode === "distance"
      ? `Klik titik di peta (${pointCount}/2). Garis & titik akan mengikuti kursor; klik ganda untuk mengunci.`
      : mode === "rectangle"
        ? pointCount === 0
          ? "Klik sudut pertama kotak di peta, lalu gerakkan mouse untuk membentuk kotak."
          : "Gerakkan mouse untuk mengatur ukuran kotak, lalu klik sudut kedua."
        : `Klik titik sudut di peta (${pointCount}/3). Garis & area mengikuti kursor; klik ganda untuk mengunci.`;

  return (
    <div className="spatial-measure-card" role="region" aria-label="Alat Ukur Spasial">
      <div className="spatial-measure-header">
        <span className="spatial-measure-title">Ukur Spasial</span>
        <Button minimal small icon="cross" title="Tutup (Esc)" onClick={onClose} />
      </div>

      <div className="spatial-measure-tabs" role="tablist">
        {MODE_TABS.map((tab) => (
          <button
            key={tab.id}
            type="button"
            role="tab"
            aria-selected={mode === tab.id}
            className={`spatial-measure-tab ${mode === tab.id ? "active" : ""}`}
            onClick={() => onSelectMode(tab.id)}
          >
            {tab.label}
          </button>
        ))}
      </div>

      <div className="spatial-measure-body">
        {error ? (
          <div className="spatial-measure-error">{error}</div>
        ) : isCalculating ? (
          <div className="spatial-measure-loading">
            <Spinner size={14} />
            <span>Menghitung geodesik…</span>
          </div>
        ) : needsMorePoints ? (
          <div className="spatial-measure-hint">{hintText}</div>
        ) : mode === "distance" && metrics.distanceMeters !== null ? (
          <div className="spatial-measure-metrics">
            <div className="spatial-measure-row">
              <span className="spatial-measure-label">Total Jarak</span>
              <span className="spatial-measure-value">{formatMeters(metrics.distanceMeters)}</span>
            </div>
            <div className="spatial-measure-sub">
              {pointCount} titik • {pointCount - 1} segmen{" "}
              {isLocked ? "(Terkunci)" : "(Klik lanjut / 2× klik kunci)"}
            </div>
          </div>
        ) : metrics.areaSquareMeters !== null && metrics.perimeterMeters !== null ? (
          <div className="spatial-measure-metrics">
            <div className="spatial-measure-row">
              <span className="spatial-measure-label">Luas Area</span>
              <span className="spatial-measure-value">
                {formatSquareMeters(metrics.areaSquareMeters)}
              </span>
            </div>
            <div className="spatial-measure-row">
              <span className="spatial-measure-label">Keliling</span>
              <span className="spatial-measure-value">{formatMeters(metrics.perimeterMeters)}</span>
            </div>
            <div className="spatial-measure-sub">
              {mode === "rectangle"
                ? "Kotak 4 sudut (Klik peta untuk kotak baru)"
                : `${pointCount} titik ${isLocked ? "(Terkunci)" : "(Klik lanjut / 2× klik kunci)"}`}
            </div>
          </div>
        ) : null}
      </div>

      <div className="spatial-measure-actions">
        {mode !== "rectangle" && !needsMorePoints && (
          <Button
            minimal
            small
            icon={isLocked ? "edit" : "tick"}
            text={isLocked ? "Lanjut" : "Selesai"}
            onClick={onToggleLock}
          />
        )}
        <Button
          minimal
          small
          icon="undo"
          text="Undo"
          disabled={pointCount === 0}
          onClick={onUndo}
        />
        <Button
          minimal
          small
          icon="trash"
          text="Reset"
          disabled={pointCount === 0}
          onClick={onClear}
        />
      </div>
    </div>
  );
};
