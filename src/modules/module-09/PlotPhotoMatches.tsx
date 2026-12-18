import { HTMLSelect, Spinner } from "@blueprintjs/core";

import type { StoredImage } from "../module-01/sessionCommands";
import type { MatchedPhoto, PhotoMatchMethod, PlotPhotoMatch, PlotRecord } from "./plotCommands";
import { photoFileName } from "./plotAnalytics";
import { useI18n, type MessageKey } from "../../lib/i18n";

/** Label of an automatic match, per way the photo was chosen. */
const MATCH_LABELS: Record<PhotoMatchMethod, MessageKey> = {
  overlap: "m09.analyse.matchOverlap",
  nearest: "m09.analyse.matchNearest",
};

/** Colour of an automatic match: a covered plot reads as fine, a nearest one as a warning. */
const MATCH_COLOURS: Record<PhotoMatchMethod, string> = {
  overlap: "var(--text-body)",
  nearest: "var(--warning-text)",
};

/**
 * Flight Session source: each selected plot with the photo matched to it
 * (`match_plot_photos`): its file name and how much of the plot it covers.
 * Only a plot with no geotagged match gets a photo selector.
 */
export function PlotPhotoMatches({
  plots,
  matches,
  images,
  manualImageIds,
  loading,
  disabled,
  onPick,
}: {
  plots: readonly PlotRecord[];
  matches: readonly PlotPhotoMatch[];
  images: readonly StoredImage[];
  manualImageIds: Readonly<Record<string, string>>;
  loading: boolean;
  disabled: boolean;
  onPick: (plotId: string, imageId: string) => void;
}) {
  const { t, formatNumber } = useI18n();

  const matchLabel = (photo: MatchedPhoto): string =>
    t(MATCH_LABELS[photo.method], {
      name: photo.fileName,
      coverage: formatNumber(photo.coveragePct, { maximumFractionDigits: 1 }),
      distance: formatNumber(photo.distanceM, { maximumFractionDigits: 0 }),
    });

  const manualPicker = (plot: PlotRecord) => (
    <HTMLSelect
      fill
      minimal
      value={manualImageIds[plot.id] ?? ""}
      disabled={disabled || images.length === 0}
      onChange={(event) => onPick(plot.id, event.currentTarget.value)}
      options={[
        { label: t("m09.analyse.choosePhoto"), value: "" },
        ...images.map((image) => ({ label: photoFileName(image), value: image.id })),
      ]}
    />
  );

  const matchView = (plot: PlotRecord) => {
    const photo = matches.find((entry) => entry.plotId === plot.id)?.photo ?? null;
    return photo === null ? (
      manualPicker(plot)
    ) : (
      <span style={{ color: MATCH_COLOURS[photo.method] }}>{matchLabel(photo)}</span>
    );
  };

  return (
    <>
      <div className="bp6-label" style={{ marginTop: 12 }}>
        {t("m09.analyse.photoPerPlot")}
      </div>
      {loading && (
        <div style={{ display: "flex", gap: 8, alignItems: "center", fontSize: 12 }}>
          <Spinner size={16} />
          {t("m09.analyse.matching")}
        </div>
      )}
      {!loading && (
        <div
          style={{
            maxHeight: 180,
            overflowY: "auto",
            border: "1px solid var(--border)",
            borderRadius: 8,
            background: "var(--surface-muted)",
            fontSize: 12,
          }}
        >
          {plots.map((plot) => (
            <div
              key={plot.id}
              style={{
                display: "grid",
                gridTemplateColumns: "minmax(80px, 1fr) 2fr",
                gap: 8,
                alignItems: "center",
                padding: "6px 10px",
                borderBottom: "1px solid var(--border)",
              }}
            >
              <strong style={{ overflow: "hidden", textOverflow: "ellipsis" }}>{plot.name}</strong>
              {matchView(plot)}
            </div>
          ))}
        </div>
      )}
    </>
  );
}
