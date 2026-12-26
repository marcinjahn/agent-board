/* Where the files of the page are that tests read as text. */

import fs from "node:fs";
import path from "node:path";

const ROOT = path.join(import.meta.dirname, "..", "..", "..");
const SOURCES = path.join(ROOT, "web", "src");

export const PAGE = path.join(ROOT, "board.html");
export const PAGE_SCRIPT = path.join(ROOT, "board.js");
export const VIEWS_SCRIPT = path.join(SOURCES, "views.js");
export const VIEW_MODULES = path.join(SOURCES, "views");
export const STYLES = path.join(ROOT, "styles");
export const SERVICE_WORKER = path.join(ROOT, "service-worker.js");
export const USERSCRIPT = path.join(ROOT, "deploy-hub.user.js");
export const VIEWS_DOCUMENT = path.join(ROOT, "docs", "custom-views.md");

/* Every script of the page's own. */
export const SCRIPTS = [
  ...new Set([
    PAGE_SCRIPT,
    ...fs
      .readdirSync(SOURCES, { recursive: true })
      .filter((file) => file.endsWith(".js"))
      .map((file) => path.join(SOURCES, file)),
  ]),
];
