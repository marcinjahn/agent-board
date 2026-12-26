/* How much waits for the user, in the title and on the icon of the page. */

const PLAIN_TITLE = "agent-board";

let shownCount = 0;

/* The title and the icon are written only when the count changes, and the icon's link is replaced
   rather than edited because some browsers only notice a newly inserted one. */
export function showNeedsYouCount(count: number): void {
  if (count === shownCount) return;
  shownCount = count;
  document.title = count > 0 ? "(" + count + ") " + PLAIN_TITLE : PLAIN_TITLE;
  const icon = document.createElement("link");
  icon.setAttribute("rel", "icon");
  icon.setAttribute("type", "image/svg+xml");
  icon.setAttribute("href", count > 0 ? "favicon-badge.svg" : "favicon.svg");
  document.querySelector('link[rel="icon"]')?.replaceWith(icon);
}
