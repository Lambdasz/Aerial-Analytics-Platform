import type { ComponentType } from "react";
import type { IconType } from "react-icons";
import {
  LuFlaskConical,
  LuHistory,
  LuImages,
  LuLayoutDashboard,
  LuMap,
  LuPlug2,
  LuTrees,
} from "react-icons/lu";

import type { MessageKey } from "../lib/i18n";
import { Module01Page } from "../modules/module-01/Module01Page";
import { Module02Page } from "../modules/module-02/Module02Page";
import { Module03Page } from "../modules/module-03";
import { Module07Page } from "../modules/module-07/Module07Page";
import { Module10Page } from "../modules/module-10/Module10Page";
import { Module11Page } from "../modules/module-11/Module11Page";
import { Example } from "./example";

export interface ModuleEntry {
  readonly id: string;
  readonly moduleNumber: number;
  readonly slug: string;
  /** i18n key of the sidebar label. */
  readonly labelKey: MessageKey;
  readonly icon: IconType;
  readonly Page: ComponentType;
}

export const MODULES: readonly ModuleEntry[] = [
  {
    id: "module-01",
    moduleNumber: 1,
    slug: "image-project-manager",
    labelKey: "shell.module.imageProjectManager",
    icon: LuImages,
    Page: Module01Page,
  },
  {
    id: "module-02",
    moduleNumber: 2,
    slug: "plugin-system",
    labelKey: "shell.module.pluginSystem",
    icon: LuPlug2,
    Page: Module02Page,
  },
  {
    id: "module-03",
    moduleNumber: 3,
    slug: "map-explorer",
    labelKey: "shell.module.mapExplorer",
    icon: LuMap,
    Page: Module03Page,
  },
  {
    id: "module-07",
    moduleNumber: 7,
    slug: "tree-detection",
    labelKey: "shell.module.treeDetection",
    icon: LuTrees,
    Page: Module07Page,
  },
  {
    id: "module-10",
    moduleNumber: 10,
    slug: "temporal-change",
    labelKey: "shell.module.temporalChange",
    icon: LuHistory,
    Page: Module10Page,
  },
  {
    id: "module-11",
    moduleNumber: 11,
    slug: "dashboard-reporting",
    labelKey: "shell.module.dashboardReporting",
    icon: LuLayoutDashboard,
    Page: Module11Page,
  },
  {
    id: "example",
    moduleNumber: 99,
    slug: "examples",
    labelKey: "shell.module.examples",
    icon: LuFlaskConical,
    Page: Example,
  },
];

// Initial page
export const DEFAULT_MODULE_ID = MODULES[0].id;

// check module existance
export function findModule(id: string): ModuleEntry {
  return MODULES.find((entry) => entry.id === id) ?? MODULES[0];
}

// normalize raw URL
export function normalizeSlug(raw: string): string {
  return raw.trim().replace(/^#/, "").replace(/^\/+/, "").replace(/\/+$/, "").toLowerCase();
}

// Look url slug
export function findModuleBySlug(raw: string): ModuleEntry | undefined {
  const slug = normalizeSlug(raw);
  if (!slug) return undefined;
  return MODULES.find((entry) => entry.slug === slug || entry.id === slug);
}

export function moduleHash(entry: ModuleEntry): string {
  return `#/${entry.slug}`;
}
