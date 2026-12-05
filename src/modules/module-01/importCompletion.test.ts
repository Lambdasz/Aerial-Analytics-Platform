import { beforeEach, describe, expect, it, vi } from "vitest";
import { importImages, type DuplicateFlag, type ImportReport } from "../../lib/imageImport";
import { importPickedSources } from "./importCompletion";

vi.mock("../../lib/imageImport", () => ({ importImages: vi.fn() }));

const runImport = vi.mocked(importImages);
const sessionId = "destination";
const duplicate: DuplicateFlag = {
  source_path: "/first/same.jpg",
  existing_image_id: "retained",
  content_hash: "same-bytes",
};
const firstFolder = { path: "/first", kind: "folder" } as const;
const secondFolder = { path: "/second", kind: "folder" } as const;
const file = { path: "/picked.jpg", kind: "file" } as const;

function report(fields: Partial<ImportReport> = {}): ImportReport {
  return {
    session_id: sessionId,
    imported_image_ids: [],
    duplicates: [],
    rejected: [],
    warnings: [],
    not_analysis_ready: [],
    ...fields,
  };
}

describe("importPickedSources", () => {
  beforeEach(() => runImport.mockReset());

  it("returns the ordinary import report", async () => {
    const accepted = report({ imported_image_ids: ["new"] });
    runImport.mockResolvedValueOnce(accepted);

    await expect(importPickedSources(sessionId, [file], undefined)).resolves.toEqual({
      report: accepted,
    });
    expect(runImport).toHaveBeenCalledExactlyOnceWith(sessionId, [file.path], {
      onProgress: undefined,
    });
  });

  it("preserves two source paths pointing to the same image along with other batch outcomes", async () => {
    const repeatedMatch = { ...duplicate, source_path: "/second/same.jpg" };
    const warning = { source_path: "/second/raw.dng", reason: "JPEG sibling missing" };
    const rejected = {
      source_path: "/second/bad.jpg",
      reason: { MagicMismatch: { path: "/second/bad.jpg" } },
    };
    runImport
      .mockResolvedValueOnce(report({ imported_image_ids: ["new"], duplicates: [duplicate] }))
      .mockResolvedValueOnce(
        report({ duplicates: [repeatedMatch], warnings: [warning], rejected: [rejected] }),
      );

    await expect(importPickedSources(sessionId, [file, secondFolder], undefined)).resolves.toEqual({
      report: report({
        imported_image_ids: ["new"],
        duplicates: [duplicate, repeatedMatch],
        warnings: [warning],
        rejected: [rejected],
      }),
    });
  });

  it("preserves duplicates alongside warnings and rejections even with no accepted files", async () => {
    const mixed = report({
      duplicates: [duplicate],
      warnings: [{ source_path: "/first/warning.jpg", reason: "example warning" }],
      rejected: [
        { source_path: "/first/deleted.jpg", reason: { NotAFile: { path: "/first/deleted.jpg" } } },
      ],
    });
    runImport.mockResolvedValueOnce(mixed);

    await expect(importPickedSources(sessionId, [firstFolder], undefined)).resolves.toEqual({
      report: mixed,
    });
  });

  it("preserves a duplicate-only first folder when a later folder throws", async () => {
    const duplicatesOnly = report({ duplicates: [duplicate] });
    runImport
      .mockResolvedValueOnce(duplicatesOnly)
      .mockRejectedValueOnce(new Error("disconnected"));

    await expect(
      importPickedSources(sessionId, [firstFolder, secondFolder], undefined),
    ).resolves.toEqual({
      report: duplicatesOnly,
      laterBatchError: { sourcePath: "/second", message: "disconnected" },
    });
    expect(runImport).toHaveBeenCalledTimes(2);
  });

  it("preserves committed images after a later error and stops subsequent batches", async () => {
    const accepted = report({ imported_image_ids: ["new"] });
    runImport.mockResolvedValueOnce(accepted).mockRejectedValueOnce(new Error("disconnected"));

    await expect(
      importPickedSources(sessionId, [file, firstFolder, secondFolder], undefined),
    ).resolves.toEqual({
      report: accepted,
      laterBatchError: { sourcePath: "/first", message: "disconnected" },
    });
    expect(runImport).toHaveBeenCalledTimes(2);
  });

  it("throws the original error if the first batch fails", async () => {
    const error = new Error("unreadable");
    runImport.mockRejectedValueOnce(error);

    await expect(
      importPickedSources(sessionId, [firstFolder, secondFolder], undefined),
    ).rejects.toBe(error);
    expect(runImport).toHaveBeenCalledTimes(1);
  });
});
