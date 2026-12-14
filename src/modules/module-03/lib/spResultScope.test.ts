import { describe, expect, it } from "vitest";
import {
  filterSpatialResultsForProject,
  matchesActiveProject,
  normalizeProjectId,
} from "./spResultScope";

describe("spResultScope pure helpers", () => {
  it("normalizes blank and whitespace-only project IDs to null", () => {
    expect(normalizeProjectId("  proj_a  ")).toBe("proj_a");
    expect(normalizeProjectId("")).toBeNull();
    expect(normalizeProjectId("   ")).toBeNull();
    expect(normalizeProjectId(null)).toBeNull();
    expect(normalizeProjectId(undefined)).toBeNull();
  });

  it("matches only exact non-empty project IDs (strict project isolation)", () => {
    expect(matchesActiveProject("proj_a", "proj_a")).toBe(true);
    expect(matchesActiveProject(" proj_a ", "proj_a")).toBe(true);
    expect(matchesActiveProject("proj_b", "proj_a")).toBe(false);
    expect(matchesActiveProject(null, "proj_a")).toBe(false);
    expect(matchesActiveProject(undefined, "proj_a")).toBe(false);
    expect(matchesActiveProject("proj_a", null)).toBe(false);
    expect(matchesActiveProject(null, null)).toBe(false);
  });

  it("filters spatial results strictly for activeProjectId", () => {
    const items = [
      { id: "sp_a1", project_id: "proj_a" },
      { id: "sp_a2", project_id: "proj_a" },
      { id: "sp_b1", project_id: "proj_b" },
      { id: "sp_legacy", project_id: null },
    ];

    expect(filterSpatialResultsForProject(items, "proj_a").map((i) => i.id)).toEqual([
      "sp_a1",
      "sp_a2",
    ]);
    expect(filterSpatialResultsForProject(items, "proj_b").map((i) => i.id)).toEqual(["sp_b1"]);
    expect(filterSpatialResultsForProject(items, "proj_new")).toEqual([]);
    expect(filterSpatialResultsForProject(items, null)).toEqual([]);
  });
});
