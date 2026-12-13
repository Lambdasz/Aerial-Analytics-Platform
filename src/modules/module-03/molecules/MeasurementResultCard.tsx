import React from "react";
import { Button, Spinner } from "@blueprintjs/core";
import type { MeasurementMetrics, MeasurementMode } from "../types/map";
import { useI18n, type MessageKey } from "../../../lib/i18n";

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

const formatMeters = (meters: number, tag: string): string =>
  meters >= 1000
    ? `${(meters / 1000).toLocaleString(tag, { maximumFractionDigits: 3 })} km`
    : `${meters.toLocaleString(tag, { maximumFractionDigits: 2 })} m`;

const formatSquareMeters = (sqMeters: number, tag: string): string => {
  const base = `${sqMeters.toLocaleString(tag, { maximumFractionDigits: 2 })} m²`;
  if (sqMeters >= 10_000) {
    return `${base} (${(sqMeters / 10_000).toLocaleString(tag, { maximumFractionDigits: 3 })} ha)`;
  }
  return base;
};

const MODE_TABS: ReadonlyArray<{ id: ActiveMeasurementMode; label: MessageKey }> = [
  { id: "distance", label: "m03.measure.distance" },
  { id: "area", label: "m03.geom.polygon" },
  { id: "rectangle", label: "m03.measure.rectangle" },
];

/**
 * Presentational molecule for the spatial measurement results panel (Distance / Polygon / Rectangle).
 * Does not directly access the Leaflet instance or IPC.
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
  const { t, intlTag } = useI18n();
  const minRequired = mode === "area" ? 3 : 2;
  const needsMorePoints = pointCount < minRequired;

  const hintText =
    mode === "distance"
      ? t("m03.measure.hintDistance", { count: pointCount })
      : mode === "rectangle"
        ? pointCount === 0
          ? t("m03.measure.hintRectStart")
          : t("m03.measure.hintRectSize")
        : t("m03.measure.hintArea", { count: pointCount });

  return (
    <div className="spatial-measure-card" role="region" aria-label={t("m03.measure.ariaLabel")}>
      <div className="spatial-measure-header">
        <span className="spatial-measure-title">{t("m03.measure.title")}</span>
        <Button minimal small icon="cross" title={t("m03.measure.close")} onClick={onClose} />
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
            {t(tab.label)}
          </button>
        ))}
      </div>

      <div className="spatial-measure-body">
        {error ? (
          <div className="spatial-measure-error">{error}</div>
        ) : isCalculating ? (
          <div className="spatial-measure-loading">
            <Spinner size={14} />
            <span>{t("m03.measure.calculating")}</span>
          </div>
        ) : needsMorePoints ? (
          <div className="spatial-measure-hint">{hintText}</div>
        ) : mode === "distance" && metrics.distanceMeters !== null ? (
          <div className="spatial-measure-metrics">
            <div className="spatial-measure-row">
              <span className="spatial-measure-label">{t("m03.measure.totalDistance")}</span>
              <span className="spatial-measure-value">
                {formatMeters(metrics.distanceMeters, intlTag)}
              </span>
            </div>
            <div className="spatial-measure-sub">
              {t("m03.ann.points", { count: pointCount })} •{" "}
              {t("m03.measure.segments", { count: pointCount - 1 })}{" "}
              {isLocked ? t("m03.measure.locked") : t("m03.measure.lockHint")}
            </div>
          </div>
        ) : metrics.areaSquareMeters !== null && metrics.perimeterMeters !== null ? (
          <div className="spatial-measure-metrics">
            <div className="spatial-measure-row">
              <span className="spatial-measure-label">{t("m03.measure.area")}</span>
              <span className="spatial-measure-value">
                {formatSquareMeters(metrics.areaSquareMeters, intlTag)}
              </span>
            </div>
            <div className="spatial-measure-row">
              <span className="spatial-measure-label">{t("m03.measure.perimeter")}</span>
              <span className="spatial-measure-value">
                {formatMeters(metrics.perimeterMeters, intlTag)}
              </span>
            </div>
            <div className="spatial-measure-sub">
              {mode === "rectangle"
                ? t("m03.measure.rectInfo")
                : `${t("m03.ann.points", { count: pointCount })} ${isLocked ? t("m03.measure.locked") : t("m03.measure.lockHint")}`}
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
            text={isLocked ? t("m03.measure.continue") : t("m03.measure.done")}
            onClick={onToggleLock}
          />
        )}
        <Button
          minimal
          small
          icon="undo"
          text={t("m03.measure.undo")}
          disabled={pointCount === 0}
          onClick={onUndo}
        />
        <Button
          minimal
          small
          icon="trash"
          text={t("m03.measure.reset")}
          disabled={pointCount === 0}
          onClick={onClear}
        />
      </div>
    </div>
  );
};
