import { useCallback, useEffect, useState } from "react";

import { CurrentProjectProvider } from "./CurrentProjectContext";
import { Navbar } from "./Navbar";
import { Sidebar } from "./Sidebar";
import { DEFAULT_MODULE_ID, findModule, findModuleBySlug, moduleHash } from "./modules";

const SIDEBAR_COLLAPSED_KEY = "aap_sidebar_collapsed";
const SIDEBAR_WIDTH_KEY = "aap_sidebar_width";
export const DEFAULT_SIDEBAR_WIDTH = 260;
export const MIN_SIDEBAR_WIDTH = 220;
export const MAX_SIDEBAR_WIDTH = 520;

function clampSidebarWidth(width: number): number {
  return Math.min(MAX_SIDEBAR_WIDTH, Math.max(MIN_SIDEBAR_WIDTH, Math.round(width)));
}

function readStoredCollapsed(): boolean {
  try {
    return window.localStorage.getItem(SIDEBAR_COLLAPSED_KEY) === "true";
  } catch {
    return false;
  }
}

function readStoredWidth(): number {
  try {
    const raw = window.localStorage.getItem(SIDEBAR_WIDTH_KEY);
    if (!raw) return DEFAULT_SIDEBAR_WIDTH;
    const parsed = Number(raw);
    return Number.isFinite(parsed) ? clampSidebarWidth(parsed) : DEFAULT_SIDEBAR_WIDTH;
  } catch {
    return DEFAULT_SIDEBAR_WIDTH;
  }
}

export function AppShell() {
  // Read the URL syncs on first render
  const [activeModuleId, setActiveModuleId] = useState(
    () => findModuleBySlug(window.location.hash)?.id ?? DEFAULT_MODULE_ID,
  );
  const [sidebarCollapsed, setSidebarCollapsed] = useState(readStoredCollapsed);
  const [sidebarWidth, setSidebarWidth] = useState(readStoredWidth);

  const activeModule = findModule(activeModuleId);
  const ActivePage = activeModule.Page;

  const toggleSidebar = useCallback(() => {
    setSidebarCollapsed((prev) => {
      const next = !prev;
      try {
        window.localStorage.setItem(SIDEBAR_COLLAPSED_KEY, String(next));
      } catch {
        // Ignore storage errors in restricted environments.
      }
      return next;
    });
  }, []);

  const handleResizeSidebar = useCallback((nextWidth: number) => {
    const clamped = clampSidebarWidth(nextWidth);
    setSidebarWidth(clamped);
    try {
      window.localStorage.setItem(SIDEBAR_WIDTH_KEY, String(clamped));
    } catch {
      // Ignore storage errors in restricted environments.
    }
  }, []);

  // Writes slug to url
  const navigateToModule = useCallback((moduleId: string) => {
    const entry = findModule(moduleId);
    const target = moduleHash(entry);
    if (window.location.hash === target) {
      setActiveModuleId(entry.id);
      return;
    }

    // Assigning to location.hash pushes a history entry → Back/Forward work.
    window.location.hash = target;
  }, []);

  // Single source of truth: the URL. Anything that changes it updates the page.
  useEffect(() => {
    const syncFromUrl = () => {
      const entry = findModuleBySlug(window.location.hash);
      if (entry) {
        setActiveModuleId(entry.id);
        return;
      }

      // Empty or unknown slug: fall back to the default and clean the URL.
      const fallback = findModule(DEFAULT_MODULE_ID);
      window.history.replaceState(null, "", moduleHash(fallback));
      setActiveModuleId(fallback.id);
    };

    syncFromUrl(); // normalise on first load
    window.addEventListener("hashchange", syncFromUrl);
    return () => window.removeEventListener("hashchange", syncFromUrl);
  }, []);

  // Cross-module navigation: pages dispatch `open-module` with a module id (or slug).
  useEffect(() => {
    const handleOpenModule = (event: Event) => {
      const detail = (event as CustomEvent<{ moduleId?: string; slug?: string }>).detail;
      const key = detail?.moduleId ?? detail?.slug;
      if (!key) return;

      const entry = findModuleBySlug(key);
      if (entry) navigateToModule(entry.id);
    };

    window.addEventListener("open-module", handleOpenModule);
    return () => window.removeEventListener("open-module", handleOpenModule);
  }, [navigateToModule]);

  return (
    <CurrentProjectProvider>
      <div className="app-shell">
        <Navbar sidebarCollapsed={sidebarCollapsed} onToggleSidebar={toggleSidebar} />
        <div className="app-shell_body">
          <Sidebar
            activeModuleId={activeModuleId}
            onSelectModule={navigateToModule}
            collapsed={sidebarCollapsed}
            onClose={() => {
              setSidebarCollapsed(true);
              try {
                window.localStorage.setItem(SIDEBAR_COLLAPSED_KEY, "true");
              } catch {
                // Ignore storage errors in restricted environments.
              }
            }}
            width={sidebarWidth}
            onResizeWidth={handleResizeSidebar}
          />
          <main className="app-shell_content">
            <ActivePage />
          </main>
        </div>
      </div>
    </CurrentProjectProvider>
  );
}
