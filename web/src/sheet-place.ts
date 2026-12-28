/* Where a sheet over the Overview stands: the box of the pane as far as it is seen, handed to the
   style sheet. A sheet lies in the browser's top layer, so no pane can hold it. */

import { mainScroll, pagePane } from "./page.tsx";
import { scrollerOf } from "./place.ts";
import { seenBox } from "./rules/page-layout.ts";
import * as LayoutStore from "./stores/layout.ts";
import * as OpenedStore from "./stores/opened.ts";

/* To be called when such a sheet opens and after whatever may move or resize the pane. */
export function placeSheet(): void {
  if (!OpenedStore.opened.value) return;
  const pane = scrollerOf(mainScroll()).getBoundingClientRect();
  const box = seenBox(
    pane,
    LayoutStore.frameInUse.value,
    LayoutStore.viewportSeen.value,
  );
  const root = document.documentElement.style;
  root.setProperty("--sheet-pane-top", `${box.top}px`);
  root.setProperty("--sheet-pane-left", `${box.left}px`);
  root.setProperty("--sheet-pane-width", `${box.width}px`);
  root.setProperty("--sheet-pane-height", `${box.height}px`);
}

/* The panes also change without the window, by their handles and as one beside them closes. */
export function followPane(): void {
  const observer = new ResizeObserver(placeSheet);
  observer.observe(pagePane());
  observer.observe(mainScroll());
}
