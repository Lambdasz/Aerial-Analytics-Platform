/**
 * Kontrak tipe data untuk ringkasan sesi foto penerbangan (Module 1 → Module 3)
 * dan mode seleksi sesi pada Session Selector Map Explorer.
 */

export interface SessionPhotoSummary {
  session_id: string;
  project_id: string;
  name: string;
  date_start?: string | null;
  date_end?: string | null;
  created_at: string;
  geotagged_photo_count: number;
  total_photo_count: number;
}

export interface ProjectPhotoSessionsSummary {
  project_id?: string | null;
  active_sessions: SessionPhotoSummary[];
  archived_session_count: number;
  default_session_id?: string | null;
}

export type SessionSelection =
  { type: "none" } | { type: "all" } | { type: "session"; sessionId: string };
