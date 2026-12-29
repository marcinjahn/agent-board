/* Where the sheet of an opened row and the session's menu stand: the box of the pane as far as it is
   seen, and how far down the page a sheet over it covers, handed to the style sheet. A sheet lies in
   the browser's top layer, so no pane can hold it. */

import { drawnAs, frameBox } from "./frame.ts";
import { mainScroll, pagePane, placesBarRoom } from "./page.tsx";
import { scrollerOf } from "./place.ts";
import { sheetPlace } from "./rules/page-layout.ts";
import * as LayoutStore from "./stores/layout.ts";
import * as OpenedStore from "./stores/opened.ts";

/* To be called when such a sheet opens and after whatever may move or resize the pane, or bring or
   take away the bar of the places over it. */
export function placeSheet(): void {
  if (!OpenedStore.opened.value && !LayoutStore.menuOpen.value) return;
  const { box, lowerEdge } = sheetPlace({
    arrangement: drawnAs("phone") ? "phone" : "desk",
    pane: scrollerOf(mainScroll()).getBoundingClientRect(),
    frame: frameBox(),
    placesRoom: placesBarRoom(),
    inUse: LayoutStore.frameInUse.value,
    viewport: LayoutStore.viewportSeen.value,
  });
  const root = document.documentElement.style;
  root.setProperty("--sheet-pane-top", `${box.top}px`);
  root.setProperty("--sheet-pane-left", `${box.left}px`);
  root.setProperty("--sheet-pane-width", `${box.width}px`);
  root.setProperty("--sheet-pane-height", `${box.height}px`);
  root.setProperty("--sheet-lower-edge", `${lowerEdge}px`);
}

/* The panes also change without the window, by their handles and as one beside them closes. */
export function followPane(): void {
  const observer = new ResizeObserver(placeSheet);
  observer.observe(pagePane());
  observer.observe(mainScroll());
}

/* The menu opens without a draw of the page. A subscriber runs as the store changes, so the box is
   measured before the menu is drawn. */
export function followMenu(): void {
  LayoutStore.menuOpen.subscribe(placeSheet);
}
