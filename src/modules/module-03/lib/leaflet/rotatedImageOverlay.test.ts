import { describe, expect, it } from "vitest";

import { composeRotatedTransform, rotationTransformSuffix } from "./rotatedImageOverlay";

describe("rotationTransformSuffix", () => {
  it("turns about the element centre", () => {
    expect(rotationTransformSuffix(200, 100, 30)).toBe(
      " translate(100px, 50px) rotate(30deg) translate(-100px, -50px)",
    );
  });

  it("adds nothing for no turn or an invalid angle", () => {
    expect(rotationTransformSuffix(200, 100, 0)).toBe("");
    expect(rotationTransformSuffix(200, 100, 360)).toBe("");
    expect(rotationTransformSuffix(200, 100, Number.NaN)).toBe("");
  });
});

describe("composeRotatedTransform", () => {
  it("keeps scale(1) in _reset so the CSS transform list matches _animateZoom", () => {
    expect(composeRotatedTransform("translate3d(10px, 20px, 0px)", 200, 100, 30, true)).toBe(
      "translate3d(10px, 20px, 0px) scale(1) translate(100px, 50px) rotate(30deg) translate(-100px, -50px)",
    );
  });

  it("preserves Leaflet's animated scale(s) during _animateZoom", () => {
    expect(
      composeRotatedTransform("translate3d(10px, 20px, 0px) scale(2)", 200, 100, 30, false),
    ).toBe(
      "translate3d(10px, 20px, 0px) scale(2) translate(100px, 50px) rotate(30deg) translate(-100px, -50px)",
    );
  });

  it("does not duplicate scale(1) if baseTransform already includes a scale", () => {
    expect(
      composeRotatedTransform("translate3d(10px, 20px, 0px) scale(2)", 200, 100, 30, true),
    ).toBe(
      "translate3d(10px, 20px, 0px) scale(2) translate(100px, 50px) rotate(30deg) translate(-100px, -50px)",
    );
  });

  it("returns baseTransform untouched when there is no rotation", () => {
    expect(composeRotatedTransform("translate3d(10px, 20px, 0px)", 200, 100, 0, true)).toBe(
      "translate3d(10px, 20px, 0px)",
    );
  });
});
