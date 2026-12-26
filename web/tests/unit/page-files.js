/* Where the files of the page are that tests read as text. */

import fs from "node:fs";
import path from "node:path";

const ROOT = path.join(import.meta.dirname, "..", "..", "..");
const SOURCES = path.join(ROOT, "web", "src");
const PUBLIC = path.join(ROOT, "web", "public");

export const PAGE = path.join(ROOT, "web", "index.html");
export const PAGE_SCRIPT = path.join(SOURCES, "board.js");
export const BOARD_READING = path.join(SOURCES, "board-reading.ts");
export const MOUNT_SCRIPT = path.join(SOURCES, "page.tsx");
export const PLACE_KEEPER = path.join(SOURCES, "place.ts");
export const ITEM_PLACES = path.join(SOURCES, "item-place.ts");
export const COMPONENTS = path.join(SOURCES, "components");
export const SERVER_SCRIPT = path.join(SOURCES, "server.ts");
export const REMEMBERED_STORE = path.join(SOURCES, "stores", "remembered.ts");
export const TERMINAL_SCRIPT = path.join(SOURCES, "terminal.ts");
export const VIEWS_SCRIPT = path.join(SOURCES, "views.ts");
/* The files of the page that read the members of a view module. */
export const VIEW_READERS = [
  "components/custom-view.tsx",
  "decisions-lists.ts",
  "folds.ts",
  "view-details.ts",
  "view-frames.ts",
].map((file) => path.join(SOURCES, file));
export const VIEW_MODULES = path.join(SOURCES, "views");
export const STYLES = path.join(SOURCES, "styles");
export const SERVICE_WORKER = path.join(PUBLIC, "service-worker.js");
export const USERSCRIPT = path.join(PUBLIC, "deploy-hub.user.js");
export const VIEWS_DOCUMENT = path.join(ROOT, "docs", "custom-views.md");

/* Every script of the page's own. */
export const SCRIPTS = [
  ...new Set([
    PAGE_SCRIPT,
    ...fs
      .readdirSync(SOURCES, { recursive: true })
      .filter((file) => /\.[jt]sx?$/.test(file) && !file.endsWith(".d.ts"))
      .map((file) => path.join(SOURCES, file)),
  ]),
];
