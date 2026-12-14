import { describe, expect, it } from "vitest";
import { summarizeImageQuality } from "./qualityStats";

describe("summarizeImageQuality", () => {
  it("reports the score range and counts each exposure verdict", () => {
    const stats = summarizeImageQuality([
      { blurScore: 120, exposureStatus: "normal" },
      { blurScore: 40, exposureStatus: "over" },
      { blurScore: 310, exposureStatus: "normal" },
      { blurScore: 75, exposureStatus: "under" },
    ]);

    expect(stats).toEqual({
      total: 4,
      minSharpness: 40,
      maxSharpness: 310,
      normal: 2,
      over: 1,
      under: 1,
      unassessed: 0,
    });
  });

  it("keeps unscored images in the total without inventing a score", () => {
    const stats = summarizeImageQuality([
      { blurScore: null, exposureStatus: null },
      { exposureStatus: "normal" },
    ]);

    expect(stats).toMatchObject({
      total: 2,
      minSharpness: null,
      maxSharpness: null,
      normal: 1,
      unassessed: 1,
    });
  });

  it("returns an empty summary for no images", () => {
    expect(summarizeImageQuality([])).toMatchObject({ total: 0, minSharpness: null, normal: 0 });
  });
});
