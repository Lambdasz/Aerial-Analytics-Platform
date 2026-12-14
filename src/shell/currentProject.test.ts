import { describe, expect, it } from "vitest";

import type { Project } from "../modules/module-01/projectCommands";
import { reconcileStoredProject } from "./currentProject";

const makeProject = (id: string, name: string): Project => ({
  id,
  name,
  description: null,
  createdAt: "2026-01-01T00:00:00Z",
  updatedAt: "2026-01-01T00:00:00Z",
});

describe("reconcileStoredProject", () => {
  it("returns null when SQLite has no projects (fresh or wiped database)", () => {
    const stale = makeProject("11111111-1111-4111-8111-111111111111", "Old Project");
    expect(reconcileStoredProject(stale, [])).toBeNull();
  });

  it("returns null when the cached project no longer exists in SQLite", () => {
    const stale = makeProject("11111111-1111-4111-8111-111111111111", "Deleted Project");
    const other = makeProject("22222222-2222-4222-8222-222222222222", "Active Project");
    expect(reconcileStoredProject(stale, [other])).toBeNull();
  });

  it("returns the live SQLite project row when it still exists", () => {
    const cached = makeProject("11111111-1111-4111-8111-111111111111", "Old Name");
    const live = makeProject("11111111-1111-4111-8111-111111111111", "Renamed In SQLite");
    expect(reconcileStoredProject(cached, [live])).toEqual(live);
  });

  it("returns null when nothing is cached", () => {
    const live = makeProject("11111111-1111-4111-8111-111111111111", "Live");
    expect(reconcileStoredProject(null, [live])).toBeNull();
  });
});
