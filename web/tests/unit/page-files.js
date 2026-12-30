/* Where the files of the page are that tests read as text. */

import fs from "node:fs";
import path from "node:path";

const ROOT = path.join(import.meta.dirname, "..", "..", "..");
export const SOURCES = path.join(ROOT, "web", "src");
const PUBLIC = path.join(ROOT, "web", "public");

export const PAGE = path.join(ROOT, "web", "index.html");
export const BOARD_READING = path.join(SOURCES, "board-reading.ts");
export const HISTORY_SCRIPT = path.join(SOURCES, "page-history.ts");
export const OPEN_SESSION = path.join(SOURCES, "open-session.ts");
export const OPENED_DEPLOY = path.join(SOURCES, "opened-deploy.ts");
export const OPENED_ROW = path.join(SOURCES, "opened-row.ts");
export const MOUNT_SCRIPT = path.join(SOURCES, "page.tsx");
export const FRAME_SCRIPT = path.join(SOURCES, "frame.ts");
export const ITEM_PLACES = path.join(SOURCES, "item-place.ts");
export const PLACE_SCRIPT = path.join(SOURCES, "place.ts");
export const COMPONENTS = path.join(SOURCES, "components");
export const SERVER_SCRIPT = path.join(SOURCES, "server.ts");
export const REMEMBERED_STORE = path.join(SOURCES, "stores", "remembered.ts");
export const TERMINAL_SCRIPT = path.join(SOURCES, "terminal.ts");
export const VIEWS_SCRIPT = path.join(SOURCES, "views.ts");
/* The files of the page that read the members of a view module. */
export const VIEW_READERS = [
  "components/custom-view.tsx",
  "overview-lists.ts",
  "session-places.ts",
  "folds.ts",
  "view-details.ts",
  "view-frames.ts",
].map((file) => path.join(SOURCES, file));
export const VIEW_MODULES = path.join(SOURCES, "views");
export const STYLES = path.join(SOURCES, "styles");
export const MANIFEST = path.join(PUBLIC, "manifest.webmanifest");
export const SERVICE_WORKER = path.join(PUBLIC, "service-worker.js");
export const USERSCRIPT = path.join(PUBLIC, "deploy-hub.user.js");
export const VIEWS_DOCUMENT = path.join(ROOT, "docs", "custom-views.md");

/* The texts of the scripts that a page holds itself. */
export function inlineScripts(html) {
  return [
    ...html.matchAll(/<script\b(?![^>]*\ssrc=)[^>]*>([^]*?)<\/script>/g),
  ].map(([, text]) => text);
}

/* Every script of the page's own. */
export const SCRIPTS = fs
  .readdirSync(SOURCES, { recursive: true })
  .filter((file) => /\.[jt]sx?$/.test(file) && !file.endsWith(".d.ts"))
  .map((file) => path.join(SOURCES, file));
