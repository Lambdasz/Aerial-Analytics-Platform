// Sidebar.tsx

import { BackgroundTasks } from "../features/background-tasks/BackgroundTasks";
import { useI18n } from "../lib/i18n";
import { MODULES } from "./modules";

import "./style.css";

export interface SidebarProps {
  readonly activeModuleId: string;
  readonly onSelectModule: (moduleId: string) => void;
}

export function Sidebar({ activeModuleId, onSelectModule }: SidebarProps) {
  const { t } = useI18n();
  return (
    <nav className="app-shell_sidebar" aria-label={t("shell.nav.ariaLabel")}>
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
                onClick={() => {
                  onSelectModule(entry.id);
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
    </nav>
  );
}
