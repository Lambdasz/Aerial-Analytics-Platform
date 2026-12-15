import { describe, expect, it } from "vitest";
import type { DroneImageMetadata } from "../types/marker";
import type { SessionPhotoSummary } from "../types/session";
import type { StoredImageMetadata } from "../types/storage";
import {
  buildSessionLayerStates,
  computeEffectiveHiddenPhotoIds,
  filterOrthosForProject,
  filterSessionPhotos,
  flightSessionLayerId,
  groupGalleryPhotosBySession,
  groupMarkersBySession,
  parseFlightSessionLayerId,
} from "./sessionLayers";

const makeMarker = (id: string, sessionId: string, fileName: string): DroneImageMetadata => ({
  image_id: id,
  session_id: sessionId,
  file_name: fileName,
  latitude: -1.22,
  longitude: 116.85,
  altitude_agl: 80,
  heading_deg: 0,
  thumbnail_url: "",
  file_path: `/lib/${fileName}`,
});

const sessions: SessionPhotoSummary[] = [
  {
    session_id: "ses_2",
    project_id: "proj_a",
    name: "Sesi 2",
    created_at: "2026-12-12T08:00:00Z",
    geotagged_photo_count: 2,
    total_photo_count: 2,
  },
  {
    session_id: "ses_1",
    project_id: "proj_a",
    name: "Sesi 1",
    created_at: "2026-12-10T08:00:00Z",
    geotagged_photo_count: 1,
    total_photo_count: 1,
  },
  {
    session_id: "ses_empty",
    project_id: "proj_a",
    name: "Sesi Kosong",
    created_at: "2026-12-09T08:00:00Z",
    geotagged_photo_count: 0,
    total_photo_count: 0,
  },
];

describe("sessionLayers pure helpers", () => {
  it("encodes and parses flight_session layer IDs", () => {
    const id = flightSessionLayerId("ses_42");
    expect(id).toBe("flight_session:ses_42");
    expect(parseFlightSessionLayerId(id)).toBe("ses_42");
    expect(parseFlightSessionLayerId("ortho_123")).toBeNull();
  });

  it("builds per-session LayerStates ONLY for sessions with photos (zero ghost layers)", () => {
    const markers = [
      makeMarker("m1", "ses_2", "DJI_01.JPG"),
      makeMarker("m2", "ses_2", "DJI_02.JPG"),
      makeMarker("m3", "ses_1", "DJI_03.JPG"),
    ];
    const grouped = groupMarkersBySession(markers);
    const layers = buildSessionLayerStates(sessions, grouped, {}, {}, "ses_2");

    expect(layers.map((l) => l.layer_id)).toEqual(["flight_session:ses_2", "flight_session:ses_1"]);
    expect(layers[0].is_visible).toBe(true);
    expect(layers[1].is_visible).toBe(false);

    // Empty markers -> zero layers
    const emptyLayers = buildSessionLayerStates(sessions, new Map(), {}, {}, "ses_2");
    expect(emptyLayers).toEqual([]);
  });

  it("combines individual hidden photos with photos belonging to OFF sessions", () => {
    const markers = [
      makeMarker("m1", "ses_2", "DJI_01.JPG"),
      makeMarker("m2", "ses_2", "DJI_02.JPG"),
      makeMarker("m3", "ses_1", "DJI_03.JPG"),
    ];
    const grouped = groupMarkersBySession(markers);
    const layers = buildSessionLayerStates(sessions, grouped, {}, {}, "ses_2");
    const effective = computeEffectiveHiddenPhotoIds(markers, layers, new Set(["m1"]));

    expect(effective.has("m1")).toBe(true);
    expect(effective.has("m2")).toBe(false);
    expect(effective.has("m3")).toBe(true);
  });

  it("filters session photos case-insensitively", () => {
    const markers = [
      makeMarker("m1", "ses_2", "DJI_0100.JPG"),
      makeMarker("m2", "ses_2", "DJI_0200.JPG"),
    ];
    expect(filterSessionPhotos(markers, "0200").map((m) => m.image_id)).toEqual(["m2"]);
    expect(filterSessionPhotos(markers, "   ")).toHaveLength(2);
  });

  it("isolates orthomosaics strictly by active project_id", () => {
    const orthos: StoredImageMetadata[] = [
      {
        id: "ortho_1",
        project_id: "proj_a",
        filename: "Ortho A",
        category: "ortho",
        size_bytes: 100,
      },
      {
        id: "ortho_2",
        project_id: "proj_b",
        filename: "Ortho B",
        category: "ortho",
        size_bytes: 100,
      },
      {
        id: "ortho_legacy",
        project_id: null,
        filename: "Legacy",
        category: "ortho",
        size_bytes: 100,
      },
    ];
    expect(filterOrthosForProject(orthos, "proj_a").map((o) => o.id)).toEqual(["ortho_1"]);
    expect(filterOrthosForProject(orthos, "proj_new")).toEqual([]);
    expect(filterOrthosForProject(orthos, null)).toEqual([]);
  });
});

describe("groupGalleryPhotosBySession", () => {
  const surveySessions: SessionPhotoSummary[] = [
    {
      session_id: "ses_b",
      project_id: "proj_a",
      name: "Survei Blok B",
      created_at: "2026-12-12T10:00:00Z",
      geotagged_photo_count: 1,
      total_photo_count: 1,
    },
    {
      session_id: "ses_a",
      project_id: "proj_a",
      name: "Survei Blok A",
      created_at: "2026-12-10T10:00:00Z",
      geotagged_photo_count: 2,
      total_photo_count: 2,
    },
    {
      session_id: "ses_empty",
      project_id: "proj_a",
      name: "Survei kosong",
      created_at: "2026-12-01T10:00:00Z",
      geotagged_photo_count: 0,
      total_photo_count: 0,
    },
  ];

  it("puts each photo under its session name, in session order, keeping photo order", () => {
    const photos = [
      makeMarker("a1", "ses_a", "A1.JPG"),
      makeMarker("b1", "ses_b", "B1.JPG"),
      makeMarker("a2", "ses_a", "A2.JPG"),
    ];
    const groups = groupGalleryPhotosBySession(photos, surveySessions);
    expect(groups.map((group) => [group.name, group.markers.map((m) => m.image_id)])).toEqual([
      ["Survei Blok B", ["b1"]],
      ["Survei Blok A", ["a1", "a2"]],
    ]);
  });

  it("leaves out sessions without photos and collects unknown sessions last", () => {
    const orphan = { ...makeMarker("x1", "ses_gone", "X1.JPG") };
    const noSession = { ...makeMarker("x2", "", "X2.JPG"), session_id: null };
    const groups = groupGalleryPhotosBySession(
      [orphan, makeMarker("a1", "ses_a", "A1.JPG"), noSession],
      surveySessions,
    );
    expect(groups.map((group) => group.sessionId)).toEqual(["ses_a", null]);
    expect(groups[1]).toMatchObject({ name: null });
    expect(groups[1].markers.map((m) => m.image_id)).toEqual(["x1", "x2"]);
  });

  it("returns no groups without photos", () => {
    expect(groupGalleryPhotosBySession([], surveySessions)).toEqual([]);
  });
});
