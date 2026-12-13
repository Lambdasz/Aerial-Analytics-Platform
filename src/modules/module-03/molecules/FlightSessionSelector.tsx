import React from "react";
import { Icon } from "@blueprintjs/core";
import type { SessionPhotoSummary, SessionSelection } from "../types/session";
import {
  decodeSessionSelectionValue,
  encodeSessionSelectionValue,
  formatSessionOptionLabel,
} from "../lib/sessionSelection";
import { useI18n } from "../../../lib/i18n";

export interface FlightSessionSelectorProps {
  activeProjectId: string | null;
  sessions: ReadonlyArray<SessionPhotoSummary>;
  archivedSessionCount: number;
  defaultSessionId: string | null;
  selection: SessionSelection;
  onChangeSelection: (next: SessionSelection) => void;
  isLoading?: boolean;
}

/**
 * Active flight session selector for the Module 1 project in the Map Explorer sidebar header.
 * This selection serves as the shared source of truth for the Map, Layers, Gallery, and AOI matcher.
 */
export const FlightSessionSelector: React.FC<FlightSessionSelectorProps> = ({
  activeProjectId,
  sessions,
  archivedSessionCount,
  defaultSessionId,
  selection,
  onChangeSelection,
  isLoading = false,
}) => {
  const { t } = useI18n();

  const populatedSessions = sessions.filter((s) => s.geotagged_photo_count > 0);
  const totalGeotagged = populatedSessions.reduce((acc, s) => acc + s.geotagged_photo_count, 0);
  const selectedSessionEmpty =
    selection.type === "session" &&
    (sessions.find((s) => s.session_id === selection.sessionId)?.geotagged_photo_count ?? 0) === 0;

  return (
    <div
      style={{
        margin: "0 0 10px 0",
        padding: "10px 12px",
        borderRadius: "14px",
        background: "rgba(255, 255, 255, 0.9)",
        border: "1px solid rgba(226, 232, 240, 0.9)",
        boxShadow: "0 1px 3px rgba(15, 23, 42, 0.04)",
      }}
    >
      <div
        style={{
          display: "flex",
          alignItems: "center",
          justifyContent: "space-between",
          gap: "8px",
          marginBottom: "6px",
        }}
      >
        <label
          htmlFor="m03-flight-session-select"
          style={{
            display: "flex",
            alignItems: "center",
            gap: "6px",
            fontSize: "11.5px",
            fontWeight: 600,
            color: "#0f172a",
          }}
        >
          <Icon icon="layers" size={12} color="#007aff" />
          <span>{t("m03.session.label")}</span>
        </label>

        {archivedSessionCount > 0 && (
          <span
            style={{
              display: "inline-flex",
              alignItems: "center",
              gap: "4px",
              fontSize: "10.5px",
              color: "#64748b",
              fontWeight: 500,
            }}
          >
            <Icon icon="archive" size={10} color="#94a3b8" />
            {t("m03.session.archivedHidden", { count: archivedSessionCount })}
          </span>
        )}
      </div>

      {!activeProjectId ? (
        <div style={{ fontSize: "11.5px", color: "#64748b", padding: "2px 0" }}>
          {t("m03.session.noProject")}
        </div>
      ) : sessions.length === 0 && !isLoading ? (
        <div style={{ fontSize: "11.5px", color: "#64748b", padding: "2px 0" }}>
          {t("m03.session.noActiveSessions")}
        </div>
      ) : (
        <>
          <select
            id="m03-flight-session-select"
            value={encodeSessionSelectionValue(selection)}
            disabled={isLoading && sessions.length === 0}
            onChange={(event) => {
              onChangeSelection(decodeSessionSelectionValue(event.target.value));
            }}
            style={{
              width: "100%",
              padding: "6px 10px",
              borderRadius: "9px",
              border: "1px solid #cbd5e1",
              background: "#ffffff",
              color: "#0f172a",
              fontSize: "12px",
              fontWeight: 500,
              cursor: "pointer",
              outline: "none",
            }}
          >
            {sessions.map((session) => (
              <option key={session.session_id} value={session.session_id}>
                {formatSessionOptionLabel(session, session.session_id === defaultSessionId, t)}
              </option>
            ))}
            {populatedSessions.length > 1 && (
              <option value="__all__">
                {t("m03.session.allActive", {
                  sessions: populatedSessions.length,
                  photos: totalGeotagged,
                })}
              </option>
            )}
            <option value="__none__">{t("m03.session.none")}</option>
          </select>

          {selectedSessionEmpty && (
            <div style={{ fontSize: "11px", color: "#64748b", marginTop: "6px" }}>
              {t("m03.session.emptySelected")}
            </div>
          )}
        </>
      )}
    </div>
  );
};
