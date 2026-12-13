import { describe, expect, it } from "vitest";

import { rotationTransformSuffix } from "./rotatedImageOverlay";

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
