import { describe, expect, it } from "vitest";
import type { ProjectPhotoSessionsSummary } from "../types/session";
import {
  buildSessionScopeKey,
  decodeSessionSelectionValue,
  encodeSessionSelectionValue,
  resolveSessionSelection,
} from "./sessionSelection";

const sampleSummary: ProjectPhotoSessionsSummary = {
  project_id: "proj_1",
  active_sessions: [
    {
      session_id: "ses_3",
      project_id: "proj_1",
      name: "Sesi 3",
      created_at: "2026-12-12T10:00:00Z",
      geotagged_photo_count: 10,
      total_photo_count: 10,
    },
    {
      session_id: "ses_2",
      project_id: "proj_1",
      name: "Sesi 2",
      created_at: "2026-12-10T10:00:00Z",
      geotagged_photo_count: 5,
      total_photo_count: 5,
    },
  ],
  archived_session_count: 1,
  default_session_id: "ses_3",
};

describe("resolveSessionSelection", () => {
  it("defaults to the newest populated active session when nothing is saved", () => {
    expect(resolveSessionSelection(sampleSummary, null)).toEqual({
      type: "session",
      sessionId: "ses_3",
    });
  });

  it("keeps a valid saved selection", () => {
    expect(resolveSessionSelection(sampleSummary, { type: "session", sessionId: "ses_2" })).toEqual(
      { type: "session", sessionId: "ses_2" },
    );
    expect(resolveSessionSelection(sampleSummary, { type: "all" })).toEqual({ type: "all" });
    expect(resolveSessionSelection(sampleSummary, { type: "none" })).toEqual({ type: "none" });
  });

  it("falls back to default active session when saved session was archived or deleted", () => {
    expect(
      resolveSessionSelection(sampleSummary, { type: "session", sessionId: "ses_archived" }),
    ).toEqual({ type: "session", sessionId: "ses_3" });
  });

  it("returns none when project has no populated active sessions (no ghost layer)", () => {
    const emptySummary: ProjectPhotoSessionsSummary = {
      project_id: "proj_empty",
      active_sessions: [],
      archived_session_count: 0,
      default_session_id: null,
    };
    expect(resolveSessionSelection(emptySummary, null)).toEqual({ type: "none" });
    expect(resolveSessionSelection(emptySummary, { type: "all" })).toEqual({ type: "none" });
  });
});

describe("session selection encoding and scope keys", () => {
  it("round-trips select option values", () => {
    for (const sel of [
      { type: "none" as const },
      { type: "all" as const },
      { type: "session" as const, sessionId: "ses_2" },
    ]) {
      expect(decodeSessionSelectionValue(encodeSessionSelectionValue(sel))).toEqual(sel);
    }
  });

  it("builds distinct scope keys per project and mode", () => {
    expect(buildSessionScopeKey("p1", { type: "none" })).toBe("p1:none");
    expect(buildSessionScopeKey("p1", { type: "all" })).toBe("p1:all");
    expect(buildSessionScopeKey("p1", { type: "session", sessionId: "s1" })).toBe("p1:session:s1");
  });
});
