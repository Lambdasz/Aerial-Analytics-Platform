// Sidebar.tsx

import { getVersion } from "@tauri-apps/api/app";
import { useCallback, useEffect, useRef, useState } from "react";
import type { PointerEvent as ReactPointerEvent } from "react";

import { BackgroundTasks } from "../features/background-tasks/BackgroundTasks";
import { useI18n } from "../lib/i18n";
import { DEFAULT_SIDEBAR_WIDTH, MAX_SIDEBAR_WIDTH, MIN_SIDEBAR_WIDTH } from "./AppShell";
import { MODULES } from "./modules";

import "./style.css";

export interface SidebarProps {
  readonly activeModuleId: string;
  readonly onSelectModule: (moduleId: string) => void;
  readonly collapsed: boolean;
  readonly onClose: () => void;
  readonly width: number;
  readonly onResizeWidth: (width: number) => void;
}

export function Sidebar({
  activeModuleId,
  onSelectModule,
  collapsed,
  onClose,
  width,
  onResizeWidth,
}: SidebarProps) {
  const { t } = useI18n();
  const [isResizing, setIsResizing] = useState(false);
  const [appVersion, setAppVersion] = useState<string | null>(null);
  const dragStateRef = useRef<{ startX: number; startWidth: number } | null>(null);

  useEffect(() => {
    let active = true;
    getVersion()
      .then((version) => {
        if (active) setAppVersion(version);
      })
      .catch(() => {
        // Running outside Tauri desktop runtime (e.g. plain Vite web preview).
      });
    return () => {
      active = false;
    };
  }, []);

  const handleResizeStart = useCallback(
    (event: ReactPointerEvent<HTMLDivElement>) => {
      if (collapsed) return;
      event.preventDefault();
      dragStateRef.current = { startX: event.clientX, startWidth: width };
      setIsResizing(true);
    },
    [collapsed, width],
  );

  useEffect(() => {
    if (!isResizing) return;

    const handlePointerMove = (event: PointerEvent) => {
      const drag = dragStateRef.current;
      if (!drag) return;
      onResizeWidth(drag.startWidth + (event.clientX - drag.startX));
    };

    const handlePointerUp = () => {
      dragStateRef.current = null;
      setIsResizing(false);
    };

    document.body.style.cursor = "col-resize";
    document.body.style.userSelect = "none";
    window.addEventListener("pointermove", handlePointerMove);
    window.addEventListener("pointerup", handlePointerUp);

    return () => {
      document.body.style.cursor = "";
      document.body.style.userSelect = "";
      window.removeEventListener("pointermove", handlePointerMove);
      window.removeEventListener("pointerup", handlePointerUp);
    };
  }, [isResizing, onResizeWidth]);

  return (
    <>
      {!collapsed && (
        <div className="app-shell_sidebar-backdrop" aria-hidden="true" onClick={onClose} />
      )}
      <div
        className={`app-shell_sidebar-wrap${collapsed ? " app-shell_sidebar-wrap--collapsed" : ""}${
          isResizing ? " app-shell_sidebar-wrap--resizing" : ""
        }`}
        style={{ width: collapsed ? 0 : width, flexBasis: collapsed ? 0 : width }}
      >
        <nav
          className="app-shell_sidebar"
          style={{ width, minWidth: width }}
          aria-label={t("shell.nav.ariaLabel")}
          aria-hidden={collapsed}
        >
          <ul className="app-shell_menu">
            {MODULES.map((entry) => {
              const active = entry.id === activeModuleId;
              const Icon = entry.icon;
              return (
                <li key={entry.id}>
                  <button
                    type="button"
                    className={`app-shell_item${active ? " app-shell_item--active" : ""}`}
                    aria-current={active ? "page" : undefined}
                    tabIndex={collapsed ? -1 : undefined}
                    onClick={() => {
                      onSelectModule(entry.id);
                      if (window.innerWidth <= 960) onClose();
                    }}
                  >
                    <Icon className="app-shell_icon" aria-hidden="true" />
                    <span className="app-shell_label">{t(entry.labelKey)}</span>
                  </button>
                </li>
              );
            })}
          </ul>

          <BackgroundTasks />

          {appVersion && <div className="app-shell_version">v{appVersion}</div>}
        </nav>

        {!collapsed && (
          <div
            role="separator"
            aria-orientation="vertical"
            aria-label="Resize sidebar"
            aria-valuemin={MIN_SIDEBAR_WIDTH}
            aria-valuemax={MAX_SIDEBAR_WIDTH}
            aria-valuenow={width}
            className={`app-shell_sidebar-resizer${isResizing ? " app-shell_sidebar-resizer--active" : ""}`}
            onPointerDown={handleResizeStart}
            onDoubleClick={() => onResizeWidth(DEFAULT_SIDEBAR_WIDTH)}
          />
        )}
      </div>
    </>
  );
}
