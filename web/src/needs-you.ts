/* The window's title, with the session on screen and how much waits for the user, which the icon of
   the page says as well, and that of the Home Screen app. */

import { permission } from "./stores/notifications.ts";

const BOARD_NAME = "agent-board";

let shownTitle = BOARD_NAME;
let shownCount = 0;
let shownSession: string | null = null;

export function showNeedsYouCount(count: number): void {
  showInTab(count);
  void showOnApp(count);
}

/* While the host is away its count is not known. The app's icon keeps the last one read, as it does
   while the app is closed. */
export function hideNeedsYouCount(): void {
  showInTab(0);
}

/* `name` is that of the session on screen, null where the sessions list is the page. */
export function nameWindow(name: string | null): void {
  shownSession = name;
  writeTitle();
}

function showInTab(count: number): void {
  const badged = shownCount > 0;
  shownCount = count;
  writeTitle();
  if (count > 0 !== badged) writeIcon(count > 0);
}

/* Told at every read, since the icon can change without the page. Not every browser has the two
   functions, and the system shows a count only for an app that may notify. */
async function showOnApp(count: number): Promise<void> {
  if (permission() !== "granted") return;
  const app: Partial<Pick<Navigator, "setAppBadge" | "clearAppBadge">> =
    navigator;
  try {
    if (count > 0) await app.setAppBadge?.(count);
    else await app.clearAppBadge?.();
  } catch (e) {}
}

function writeTitle(): void {
  const count = shownCount > 0 ? "(" + shownCount + ") " : "";
  const session = shownSession ? shownSession + " - " : "";
  const title = count + session + BOARD_NAME;
  if (title === shownTitle) return;
  shownTitle = title;
  document.title = title;
}

/* The link is replaced rather than edited because some browsers only notice a newly inserted one. */
function writeIcon(badged: boolean): void {
  const icon = document.createElement("link");
  icon.setAttribute("rel", "icon");
  icon.setAttribute("type", "image/svg+xml");
  icon.setAttribute("href", badged ? "favicon-badge.svg" : "favicon.svg");
  document.querySelector('link[rel="icon"]')?.replaceWith(icon);
}
