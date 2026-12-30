/* Scrolls the pane of a phone where the browser does not: it scrolls what holds the focus or the
   pointer, and the pane holds neither the body nor the bar. */

import { barStands } from "./frame.ts";
import { barHasFocus, pagePane } from "./page.tsx";
import { lowerEdgeRoom } from "./place.ts";
import { keyScroll, pressesButton, wheelScroll } from "./rules/page-layout.ts";
import * as LayoutStore from "./stores/layout.ts";
import * as StartFormStore from "./stores/start-form.ts";

/* For a key that nothing else on the page took. */
export function scrollPaneByKey(event: KeyboardEvent): void {
  if (event.defaultPrevented || !focusLeavesKey(event)) return;
  if (!paneIsOpen()) return;
  const pane = pagePane();
  const distance = keyScroll(pane, event, pane.clientHeight - lowerEdgeRoom());
  if (distance === null) return;
  event.preventDefault();
  scrollPane(distance);
}

export function scrollPaneByWheel(event: WheelEvent): void {
  /* With these the browser zooms. */
  if (event.ctrlKey || event.metaKey) return;
  if (paneIsOpen()) scrollPane(wheelScroll(pagePane(), event));
}

/* The scroll of a terminal is its own and stays. */
export function scrollPaneToTop(): void {
  if (paneIsOpen()) pagePane().scrollTo({ top: 0, behavior: "instant" });
}

/* Nothing has the focus, or a button of the bar that the key does not press. */
function focusLeavesKey(event: KeyboardEvent): boolean {
  if (event.target === document.body) return true;
  return barHasFocus() && !pressesButton(event);
}

/* The page has the pane, and nothing lies over it. */
function paneIsOpen(): boolean {
  return (
    barStands() &&
    !LayoutStore.settingsOpen.value &&
    !LayoutStore.shortcutsOpen.value &&
    !LayoutStore.menuOpen.value &&
    StartFormStore.start.value.form !== "shown"
  );
}

function scrollPane(distance: number): void {
  pagePane().scrollBy({ top: distance, behavior: "instant" });
}
