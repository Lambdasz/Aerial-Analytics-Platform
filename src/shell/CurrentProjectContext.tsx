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

  // Sinkronkan cache localStorage terhadap kebenaran tabel `project` di SQLite saat startup.
  useEffect(() => {
    if (!isTauri()) return;
    const stored = readStoredProject();
    if (!stored) return;

    // Alasan teknis `let`: penanda pembatalan cleanup standar React untuk mencegah state update setelah unmount.
    let cancelled = false;

    listProjects()
      .then((liveProjects) => {
        if (cancelled) return;
        const reconciled = reconcileStoredProject(stored, liveProjects);
        setCurrentProjectState((prev) => {
          // Jangan menimpa pilihan baru apabila pengguna sudah memilih proyek lain saat fetch berlangsung.
          if (prev?.id !== stored.id) return prev;
          writeStoredProject(reconciled);
          return reconciled;
        });
      })
      .catch(() => {
        // Biarkan state saat ini jika IPC gagal sementara; tidak menghapus secara spekulatif.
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
