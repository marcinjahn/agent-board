/* The window's title, with the session on screen and how much waits for the user, which the icon of
   the page says as well. */

const BOARD_NAME = "agent-board";

let shownTitle = BOARD_NAME;
let shownCount = 0;
let shownSession: string | null = null;

export function showNeedsYouCount(count: number): void {
  const badged = shownCount > 0;
  shownCount = count;
  writeTitle();
  if (count > 0 !== badged) writeIcon(count > 0);
}

/* `name` is that of the session on screen, null where the sessions list is the page. */
export function nameWindow(name: string | null): void {
  shownSession = name;
  writeTitle();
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
