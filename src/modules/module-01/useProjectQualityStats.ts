import { useEffect, useState } from "react";
import { summarizeImageQuality, type QualityStats } from "./qualityStats";
import { getImagesBySession, type Session } from "./sessionCommands";

/**
 * Quality summary across every session of a project, or `undefined` while it is
 * loading or when any session could not be read (a partial total would mislead).
 *
 * `revision` should change whenever stored images or their scores may have
 * changed; passing the project image stats object does that.
 */
export function useProjectQualityStats(
  projectId: string,
  sessions: Session[],
  revision: unknown,
): QualityStats | undefined {
  const [result, setResult] = useState<{ projectId: string; stats: QualityStats }>();

  const hasSessions = sessions.some((session) => session.projectId === projectId);

  useEffect(() => {
    let active = true;
    const own = sessions.filter((session) => session.projectId === projectId);
    // Nothing to read: an empty result stored now would flash "no images" once sessions arrive.
    if (own.length === 0) return;
    Promise.all(own.map((session) => getImagesBySession(session.id))).then(
      (images) => {
        if (active) setResult({ projectId, stats: summarizeImageQuality(images.flat()) });
      },
      () => {
        if (active) setResult(undefined);
      },
    );
    return () => {
      active = false;
    };
  }, [projectId, sessions, revision]);

  if (!hasSessions) return summarizeImageQuality([]);
  return result?.projectId === projectId ? result.stats : undefined;
}
