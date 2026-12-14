import type { StoredImage } from "./sessionCommands";

/** Sharpness range and exposure verdicts over a set of stored images. */
export interface QualityStats {
  /** Every image row, assessed or not. */
  total: number;
  /** Lowest and highest blur score, or `null` when nothing has been scored. */
  minSharpness: number | null;
  maxSharpness: number | null;
  normal: number;
  over: number;
  under: number;
  /** Images without an exposure verdict: still queued, failed, or imported before the check. */
  unassessed: number;
}

export type QualityInput = Pick<StoredImage, "blurScore" | "exposureStatus">;

/** Pure summary of the scores the backend already stored on each image. */
export function summarizeImageQuality(images: readonly QualityInput[]): QualityStats {
  const stats: QualityStats = {
    total: images.length,
    minSharpness: null,
    maxSharpness: null,
    normal: 0,
    over: 0,
    under: 0,
    unassessed: 0,
  };

  for (const { blurScore, exposureStatus } of images) {
    if (typeof blurScore === "number") {
      stats.minSharpness =
        stats.minSharpness === null ? blurScore : Math.min(stats.minSharpness, blurScore);
      stats.maxSharpness =
        stats.maxSharpness === null ? blurScore : Math.max(stats.maxSharpness, blurScore);
    }
    stats[exposureStatus ?? "unassessed"] += 1;
  }

  return stats;
}
