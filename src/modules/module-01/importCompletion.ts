import { importImages, type ImportOptions, type ImportReport } from "../../lib/imageImport";
import { commandErrorMessage } from "./sessionCommands";

export type ImportCompletion = {
  report: ImportReport;
  laterBatchError?: { sourcePath: string; message: string };
};

export function fileNameOf(path: string): string {
  const parts = path.split(/[/\\]/);
  return parts[parts.length - 1] || path;
}

function mergeReports(left: ImportReport, right: ImportReport): ImportReport {
  return {
    session_id: left.session_id,
    imported_image_ids: [...left.imported_image_ids, ...right.imported_image_ids],
    duplicates: [...left.duplicates, ...right.duplicates],
    rejected: [...left.rejected, ...right.rejected],
    warnings: [...left.warnings, ...right.warnings],
    not_analysis_ready: [...left.not_analysis_ready, ...right.not_analysis_ready],
  };
}

/** Import explicit files together, then each folder in picker order. */
export async function importPickedSources(
  sessionId: string,
  sources: ReadonlyArray<{ path: string; kind: "file" | "folder" }>,
  onProgress: ImportOptions["onProgress"],
): Promise<ImportCompletion> {
  const files = sources.filter((item) => item.kind === "file").map((item) => item.path);
  const folders = sources.filter((item) => item.kind === "folder");
  let report = files.length > 0 ? await importImages(sessionId, files, { onProgress }) : undefined;

  for (const { path } of folders) {
    try {
      const next = await importImages(sessionId, [path], { fromFolder: true, onProgress });
      report = report ? mergeReports(report, next) : next;
    } catch (error) {
      if (!report) throw error;
      return { report, laterBatchError: { sourcePath: path, message: commandErrorMessage(error) } };
    }
  }
  if (!report) throw new Error("Pilih berkas atau folder untuk diimpor.");
  return { report };
}

export function reportSummary(report: ImportReport): string {
  const parts = [`${report.imported_image_ids.length} citra ditambahkan`];
  if (report.duplicates.length > 0) parts.push(`${report.duplicates.length} duplikat`);
  if (report.rejected.length > 0) parts.push(`${report.rejected.length} ditolak`);
  if (report.not_analysis_ready.length > 0) {
    parts.push(`${report.not_analysis_ready.length} belum siap analisis`);
  }
  return parts.join(", ");
}
