import { LuMenu } from "react-icons/lu";

import { LanguageSwitcher } from "./LanguageSwitcher";
import { ProjectSwitcher } from "./ProjectSwitcher";
import { ThemeSwitcher } from "./ThemeSwitcher";

import "./style.css";

interface NavbarProps {
  readonly sidebarCollapsed: boolean;
  readonly onToggleSidebar: () => void;
}

export function Navbar({ sidebarCollapsed, onToggleSidebar }: NavbarProps) {
  return (
    <header className="app-shell_navbar">
      <div className="app-shell_navbar-start">
        <button
          type="button"
          className="app-shell_sidebar-toggle"
          onClick={onToggleSidebar}
          aria-label="Toggle sidebar"
          aria-expanded={!sidebarCollapsed}
        >
          <LuMenu className="app-shell_sidebar-toggle-icon" aria-hidden="true" />
        </button>

        <div className="app-shell_navbar-brand">
          <span className="app-shell_navbar-bold">Aerial</span>
          <span>Analytics Platform</span>
        </div>
      </div>

      <div className="app-shell_navbar-end">
        <ThemeSwitcher />
        <LanguageSwitcher />
        <ProjectSwitcher />
      </div>
    </header>
  );
}
