import { describe, expect, it } from "vitest";
import { ANNOTATIONS_LAYER_ID, AOI_LAYER_ID } from "./layerOrder";
import {
  annotationLayerIdForFeature,
  annotationSessionLayerId,
  aoiLayerIdForFeature,
  aoiSessionLayerId,
  buildAnnotationSessionLayerStates,
  buildAoiSessionLayerStates,
  buildScopedQueryParams,
  matchesActiveEntityScope,
  parseAnnotationSessionLayerId,
  parseAoiSessionLayerId,
  resolveScopeForNewFeature,
} from "./sessionOverlays";
import type { AoiFeature } from "../types/aoi";
import type { AnnotationFeature } from "../types/layer";
import type { SessionPhotoSummary } from "../types/session";

const SESSIONS: SessionPhotoSummary[] = [
  {
    session_id: "ses_2",
    project_id: "proj_a",
    name: "Flight Sore",
    total_photo_count: 10,
    geotagged_photo_count: 8,
    created_at: "2026-12-10T10:00:00Z",
  },
  {
    session_id: "ses_1",
    project_id: "proj_a",
    name: "Flight Pagi",
    total_photo_count: 12,
    geotagged_photo_count: 12,
    created_at: "2026-12-09T08:00:00Z",
  },
];

function makeAoi(id: string, projectId: string | null, sessionId: string | null): AoiFeature {
  return {
    type: "Feature",
    properties: {
      aoi_id: id,
      project_id: projectId,
      session_id: sessionId,
      name: `Area ${id}`,
      calculated_area_sq_m: 500,
      perimeter_m: 90,
      created_at: "2026-12-10T10:00:00Z",
    },
    geometry: {
      type: "Polygon",
      coordinates: [
        [
          [116.85, -1.22],
          [116.86, -1.22],
          [116.86, -1.23],
          [116.85, -1.22],
        ],
      ],
    },
  };
}

function makeAnn(
  id: string,
  projectId: string | null,
  sessionId: string | null,
): AnnotationFeature {
  return {
    id,
    project_id: projectId,
    session_id: sessionId,
    text: `Note ${id}`,
    geometry: { type: "Point", coordinates: [116.85, -1.22] },
    created_at: "2026-12-10T10:00:00Z",
  };
}

describe("sessionOverlays pure helpers", () => {
  it("round-trips AOI and Annotation session layer IDs", () => {
    const aoiId = aoiSessionLayerId("ses_1");
    expect(aoiId).toBe("aoi_session:ses_1");
    expect(parseAoiSessionLayerId(aoiId)).toBe("ses_1");
    expect(parseAoiSessionLayerId("aoi_session:")).toBeNull();
    expect(parseAoiSessionLayerId(AOI_LAYER_ID)).toBeNull();

    const annId = annotationSessionLayerId("ses_2");
    expect(annId).toBe("annotation_session:ses_2");
    expect(parseAnnotationSessionLayerId(annId)).toBe("ses_2");
    expect(parseAnnotationSessionLayerId("annotation_session:   ")).toBeNull();
    expect(parseAnnotationSessionLayerId(ANNOTATIONS_LAYER_ID)).toBeNull();
  });

  it("maps features to per-session layer IDs or project-level fallback IDs", () => {
    expect(aoiLayerIdForFeature(makeAoi("a1", "proj_a", "ses_1"))).toBe("aoi_session:ses_1");
    expect(aoiLayerIdForFeature(makeAoi("a2", "proj_a", null))).toBe(AOI_LAYER_ID);

    expect(annotationLayerIdForFeature(makeAnn("n1", "proj_a", "ses_2"))).toBe(
      "annotation_session:ses_2",
    );
    expect(annotationLayerIdForFeature(makeAnn("n2", "proj_a", null))).toBe(ANNOTATIONS_LAYER_ID);
  });

  it("resolves target create scope across all SessionSelection modes", () => {
    expect(
      resolveScopeForNewFeature(
        "proj_a",
        { type: "session", sessionId: "ses_1" },
        "ses_2",
        SESSIONS,
      ),
    ).toEqual({ projectId: "proj_a", sessionId: "ses_1" });

    expect(resolveScopeForNewFeature("proj_a", { type: "all" }, "ses_2", SESSIONS)).toEqual({
      projectId: "proj_a",
      sessionId: "ses_2",
    });

    expect(resolveScopeForNewFeature("proj_a", { type: "all" }, null, SESSIONS)).toEqual({
      projectId: "proj_a",
      sessionId: "ses_2",
    });

    expect(resolveScopeForNewFeature("proj_a", { type: "none" }, "ses_2", SESSIONS)).toEqual({
      projectId: "proj_a",
      sessionId: null,
    });

    expect(resolveScopeForNewFeature(null, { type: "all" }, "ses_2", SESSIONS)).toEqual({
      projectId: null,
      sessionId: null,
    });
  });

  it("builds scoped IPC query params and checks real-time scope membership", () => {
    expect(buildScopedQueryParams("proj_a", { type: "session", sessionId: "ses_1" })).toEqual({
      projectId: "proj_a",
      sessionId: "ses_1",
      projectLevelOnly: false,
      includeArchived: false,
    });

    expect(buildScopedQueryParams("proj_a", { type: "none" })).toEqual({
      projectId: "proj_a",
      sessionId: null,
      projectLevelOnly: true,
      includeArchived: false,
    });

    expect(
      matchesActiveEntityScope("proj_a", "ses_1", "proj_a", {
        type: "session",
        sessionId: "ses_1",
      }),
    ).toBe(true);
    expect(
      matchesActiveEntityScope("proj_a", "ses_2", "proj_a", {
        type: "session",
        sessionId: "ses_1",
      }),
    ).toBe(false);
    expect(matchesActiveEntityScope("proj_a", null, "proj_a", { type: "none" })).toBe(true);
    expect(matchesActiveEntityScope("proj_a", "ses_1", "proj_a", { type: "none" })).toBe(false);
    expect(matchesActiveEntityScope("proj_b", "ses_1", "proj_a", { type: "all" })).toBe(false);
  });

  it("builds per-session AOI and Annotation LayerState entries with zero ghost layers", () => {
    expect(buildAoiSessionLayerStates([], SESSIONS, "proj_a", (s) => `AOI · ${s}`, "AOI")).toEqual(
      [],
    );
    expect(
      buildAnnotationSessionLayerStates([], SESSIONS, "proj_a", (s) => `Ann · ${s}`, "Annotations"),
    ).toEqual([]);

    const aoiLayers = buildAoiSessionLayerStates(
      [
        makeAoi("a1", "proj_a", "ses_1"),
        makeAoi("a2", "proj_a", "ses_2"),
        makeAoi("a_proj", "proj_a", null),
      ],
      SESSIONS,
      "proj_a",
      (s) => `AOI · ${s}`,
      "Area of Interest (AOI)",
    );
    expect(aoiLayers.map((l) => [l.layer_id, l.layer_name, l.project_id, l.session_id])).toEqual([
      ["aoi_session:ses_2", "AOI · Flight Sore", "proj_a", "ses_2"],
      ["aoi_session:ses_1", "AOI · Flight Pagi", "proj_a", "ses_1"],
      [AOI_LAYER_ID, "Area of Interest (AOI)", "proj_a", null],
    ]);

    const annLayers = buildAnnotationSessionLayerStates(
      [makeAnn("n1", "proj_a", "ses_1")],
      SESSIONS,
      "proj_a",
      (s) => `Annotations · ${s}`,
      "Spatial Annotations",
    );
    expect(annLayers).toHaveLength(1);
    expect(annLayers[0]).toMatchObject({
      layer_id: "annotation_session:ses_1",
      layer_name: "Annotations · Flight Pagi",
      category: "annotation",
      source_type: "annotation",
      project_id: "proj_a",
      session_id: "ses_1",
    });
  });
});
