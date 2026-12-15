import { useCallback, useEffect, useState } from "react";
import type { AnnotationFeature, SpatialGeometry } from "../types/layer";
import type { SessionSelection } from "../types/session";
import {
  createAnnotation,
  deleteAnnotation,
  getSavedAnnotations,
  updateAnnotation,
} from "../services/api";
import {
  buildScopedQueryParams,
  matchesActiveEntityScope,
  type EntityCreateScope,
} from "../lib/sessionOverlays";
import { localizeError } from "../../../lib/i18n/errors";

interface UseAnnotationsOptions {
  /** Active project ID from Module 1 — isolates annotations per project. */
  activeProjectId?: string | null;
  /** Active session selection from `useSessionImageMarkers` (all active sessions, or none). */
  selection?: SessionSelection;
  /** Target `(projectId, sessionId)` scope attached when creating a new annotation. */
  createScope?: EntityCreateScope;
}

interface UseAnnotationsResult {
  annotations: AnnotationFeature[];
  isLoading: boolean;
  error: string | null;
  fetchAnnotations: () => Promise<void>;
  addAnnotation: (args: {
    text: string;
    geometry: SpatialGeometry;
    id?: string;
    projectId?: string | null;
    sessionId?: string | null;
  }) => Promise<AnnotationFeature>;
  editAnnotation: (annotation: AnnotationFeature) => Promise<AnnotationFeature>;
  removeAnnotation: (id: string) => Promise<boolean>;
}

const DEFAULT_SELECTION: SessionSelection = { type: "all" };

/**
 * Custom hook for managing spatial inspection annotations (CRUD) scoped
 * per project and per session. Connected to backend SQLite storage via Tauri IPC.
 */
export function useAnnotations({
  activeProjectId = null,
  selection = DEFAULT_SELECTION,
  createScope,
}: UseAnnotationsOptions = {}): UseAnnotationsResult {
  const [annotations, setAnnotations] = useState<AnnotationFeature[]>([]);
  const [isLoading, setIsLoading] = useState<boolean>(true);
  const [error, setError] = useState<string | null>(null);

  const selectionType = selection.type;
  const selectionSessionId = selection.type === "session" ? selection.sessionId : null;

  const fetchAnnotations = useCallback(async () => {
    if (!activeProjectId) {
      setAnnotations([]);
      setIsLoading(false);
      return;
    }
    const effectiveSelection: SessionSelection =
      selectionType === "session" && selectionSessionId
        ? { type: "session", sessionId: selectionSessionId }
        : selectionType === "none"
          ? { type: "none" }
          : { type: "all" };

    setIsLoading(true);
    setError(null);
    try {
      const data = await getSavedAnnotations(
        buildScopedQueryParams(activeProjectId, effectiveSelection),
      );
      setAnnotations(data || []);
    } catch (err) {
      const msg = localizeError(err);
      setError(msg);
    } finally {
      setIsLoading(false);
    }
  }, [activeProjectId, selectionType, selectionSessionId]);

  const addAnnotation = useCallback(
    async (args: {
      text: string;
      geometry: SpatialGeometry;
      id?: string;
      projectId?: string | null;
      sessionId?: string | null;
    }): Promise<AnnotationFeature> => {
      const id = args.id || crypto.randomUUID();
      const createdAt = new Date().toISOString();
      const targetProjectId =
        args.projectId !== undefined ? args.projectId : (createScope?.projectId ?? activeProjectId);
      const targetSessionId =
        args.sessionId !== undefined ? args.sessionId : (createScope?.sessionId ?? null);

      const created = await createAnnotation({
        id,
        annotationId: id,
        projectId: targetProjectId,
        sessionId: targetSessionId,
        text: args.text,
        geometry: args.geometry,
        createdAt,
      });

      const effectiveSelection: SessionSelection =
        selectionType === "session" && selectionSessionId
          ? { type: "session", sessionId: selectionSessionId }
          : selectionType === "none"
            ? { type: "none" }
            : { type: "all" };

      if (
        !activeProjectId ||
        matchesActiveEntityScope(
          created.project_id,
          created.session_id,
          activeProjectId,
          effectiveSelection,
        )
      ) {
        setAnnotations((prev) => [created, ...prev]);
      }
      return created;
    },
    [
      activeProjectId,
      createScope?.projectId,
      createScope?.sessionId,
      selectionType,
      selectionSessionId,
    ],
  );

  const editAnnotation = useCallback(
    async (annotation: AnnotationFeature): Promise<AnnotationFeature> => {
      const updated = await updateAnnotation(annotation);
      setAnnotations((prev) =>
        prev.map((item) =>
          (item.id || item.annotation_id) === (updated.id || updated.annotation_id)
            ? updated
            : item,
        ),
      );
      return updated;
    },
    [],
  );

  const removeAnnotation = useCallback(async (id: string): Promise<boolean> => {
    const success = await deleteAnnotation(id);
    if (success) {
      setAnnotations((prev) => prev.filter((item) => item.id !== id && item.annotation_id !== id));
    }
    return success;
  }, []);

  useEffect(() => {
    // Technical reason for `let`: the React useEffect cleanup callback must cancel state
    // updates from the Tauri invoke() Promise when the scope changes or the component unmounts.
    let cancelled = false;

    if (!activeProjectId) {
      queueMicrotask(() => {
        if (!cancelled) {
          setAnnotations([]);
          setIsLoading(false);
        }
      });
      return () => {
        cancelled = true;
      };
    }

    const effectiveSelection: SessionSelection =
      selectionType === "session" && selectionSessionId
        ? { type: "session", sessionId: selectionSessionId }
        : selectionType === "none"
          ? { type: "none" }
          : { type: "all" };

    queueMicrotask(() => {
      if (!cancelled) setIsLoading(true);
    });

    getSavedAnnotations(buildScopedQueryParams(activeProjectId, effectiveSelection))
      .then((data) => {
        if (!cancelled) {
          setAnnotations(data || []);
          setIsLoading(false);
        }
      })
      .catch((err: unknown) => {
        if (!cancelled) {
          setError(localizeError(err));
          setIsLoading(false);
        }
      });

    return () => {
      cancelled = true;
    };
  }, [activeProjectId, selectionType, selectionSessionId]);

  return {
    annotations,
    isLoading,
    error,
    fetchAnnotations,
    addAnnotation,
    editAnnotation,
    removeAnnotation,
  };
}
