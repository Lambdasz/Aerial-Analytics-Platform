import { useCallback, useEffect, useMemo, useState, type ReactNode } from "react";
import { isTauri } from "@tauri-apps/api/core";

import { listProjects, type Project } from "../modules/module-01/projectCommands";
import {
  CurrentProjectContext,
  type CurrentProjectContextValue,
  readStoredProject,
  reconcileStoredProject,
  writeStoredProject,
} from "./currentProject";

export function CurrentProjectProvider({ children }: { children: ReactNode }) {
  const [currentProject, setCurrentProjectState] = useState<Project | null>(() =>
    readStoredProject(),
  );

  // Reconcile the localStorage cache against the SQLite `project` table on startup.
  useEffect(() => {
    if (!isTauri()) return;
    const stored = readStoredProject();
    if (!stored) return;

    // Technical reason for `let`: standard React cleanup cancellation flag to prevent state updates after unmount.
    let cancelled = false;

    listProjects()
      .then((liveProjects) => {
        if (cancelled) return;
        const reconciled = reconcileStoredProject(stored, liveProjects);
        setCurrentProjectState((prev) => {
          // Do not overwrite a newer selection if the user already chose another project while fetching.
          if (prev?.id !== stored.id) return prev;
          writeStoredProject(reconciled);
          return reconciled;
        });
      })
      .catch(() => {
        // Keep the current state if IPC temporarily fails; do not clear speculatively.
      });

    return () => {
      cancelled = true;
    };
  }, []);

  const setCurrentProject = useCallback((project: Project | null) => {
    writeStoredProject(project);
    setCurrentProjectState(project);
  }, []);

  const clearCurrentProject = useCallback(() => {
    writeStoredProject(null);
    setCurrentProjectState(null);
  }, []);

  const value = useMemo<CurrentProjectContextValue>(
    () => ({
      currentProject,
      currentProjectId: currentProject?.id ?? null,
      setCurrentProject,
      clearCurrentProject,
    }),
    [currentProject, setCurrentProject, clearCurrentProject],
  );

  return <CurrentProjectContext.Provider value={value}>{children}</CurrentProjectContext.Provider>;
}
