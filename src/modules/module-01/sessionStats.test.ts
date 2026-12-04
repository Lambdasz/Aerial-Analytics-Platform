import { describe, expect, it } from "vitest";
import type { Session } from "./sessionCommands";
import { calculateSessionStats, unknownCaptureDate } from "./sessionStats";

const datedSession: Session = {
  id: "dated",
  projectId: "survey",
  name: "Dated",
  status: "active",
  dateStart: "2026-10-10T13:10:00",
  dateEnd: "2026-10-10T13:10:00",
  createdAt: "2026-10-08T12:00:00Z",
  updatedAt: "2026-10-10T14:00:00Z",
};

const archivedSession: Session = {
  ...datedSession,
  id: "archived",
  name: "Archived",
  status: "archived",
  dateStart: null,
  dateEnd: null,
};

describe("calculateSessionStats", () => {
  it("counts an empty archived session and keeps undated images outside the capture range", () => {
    const sessions = [datedSession, archivedSession];
    const before = calculateSessionStats(sessions, { dated: 1, archived: 0 });
    const after = calculateSessionStats(sessions, { dated: 1, archived: 1 });

    expect(before).toMatchObject({
      totalSessions: 2,
      activeCount: 1,
      archivedCount: 1,
      durationLabel: "1 hari",
      periodLabel: "10 Okt 2026",
    });
    expect(after).toEqual(before);
  });

  it("distinguishes undated images from an empty session when there are no capture dates", () => {
    const empty = calculateSessionStats([archivedSession], { archived: 0 });
    const undated = calculateSessionStats([archivedSession], { archived: 1 });

    expect(empty.periodLabel).toBe("Belum ada citra");
    expect(undated.periodLabel).toBe(unknownCaptureDate);
    expect(undated.overallMinEpoch).toBe(0);
    expect(undated.overallMaxEpoch).toBe(0);
  });
});
