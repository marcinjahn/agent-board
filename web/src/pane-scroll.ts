/* Scrolls the pane of a phone and the Overview where the browser does not: it scrolls what holds the
   focus or the pointer, and the pane holds neither the body nor the bar. */

import { barStands, drawnAs } from "./frame.ts";
import { barHasFocus, mainScroll, pagePane } from "./page.tsx";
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
  pane.scrollBy({ top: distance, behavior: "instant" });
}

export function scrollPaneByWheel(event: WheelEvent): void {
  if (paneIsOpen()) scrollByWheel(pagePane(), event);
}

/* For what stands over the Overview without being part of what scrolls it. */
export function scrollOverviewByWheel(event: WheelEvent): void {
  if (drawnAs("desk")) scrollByWheel(mainScroll(), event);
  else scrollPaneByWheel(event);
}

function scrollByWheel(box: HTMLElement, event: WheelEvent): void {
  /* With these the browser zooms. */
  if (event.ctrlKey || event.metaKey) return;
  box.scrollBy({ top: wheelScroll(box, event), behavior: "instant" });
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
    !LayoutStore.usageOpen.value &&
    !LayoutStore.menuOpen.value &&
    StartFormStore.start.value.form !== "shown"
  );
}
