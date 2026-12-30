/* Where the sheet of an opened row, the session's menu, the sheet to resume a session and the form of
   a deploy stand: the box of the pane as far as it is seen, and how far down the page a sheet over it
   covers, handed to the style sheet. A sheet lies in the browser's top layer, so no pane can hold
   it. */

import { writeProperty } from "./css-values.ts";
import { drawnAs, frameBox } from "./frame.ts";
import { finePointer } from "./layout.ts";
import { mainScroll, pagePane, placesBarRoom } from "./page.tsx";
import { scrollerOf } from "./place.ts";
import { frameFollows, framePlace, sheetPlace } from "./rules/page-layout.ts";
import * as DeploysStore from "./stores/deploys.ts";
import * as LayoutStore from "./stores/layout.ts";
import * as OpenedStore from "./stores/opened.ts";
import * as ControlsStore from "./stores/session-controls.ts";

/* To be called when such a sheet opens and after whatever may move or resize the pane, or bring or
   take away the bar of the places over it. */
export function placeSheet(): void {
  const opened =
    OpenedStore.opened.value !== null || DeploysStore.opened.value !== null;
  const form =
    ControlsStore.resumeSheet.value !== null ||
    DeploysStore.asking.value !== null;
  if (!opened && !LayoutStore.menuOpen.value && !form) return;
  const arrangement = drawnAs("phone") ? "phone" : "desk";
  const follows = frameFollows({
    arrangement,
    finePointer: finePointer.matches,
  });
  const { box, lowerEdge } = sheetPlace({
    arrangement,
    pane: scrollerOf(mainScroll()).getBoundingClientRect(),
    frame: frameBox(),
    frameTop: follows ? frameTop() : null,
    placesRoom: placesBarRoom(),
    inUse: follows && LayoutStore.frameInUse.value,
    viewport: LayoutStore.viewportSeen.value,
  });
  writeProperty("--sheet-pane-top", box.top);
  writeProperty("--sheet-pane-left", box.left);
  writeProperty("--sheet-pane-width", box.width);
  writeProperty("--sheet-pane-height", box.height);
  writeProperty("--sheet-lower-edge", lowerEdge);
}

/* As readViewport() placed it last. */
function frameTop(): number {
  const seen = LayoutStore.viewportSeen.value;
  const place = framePlace(
    LayoutStore.frameInUse.value,
    seen && { height: seen.height, offsetTop: seen.top, scale: seen.scale },
    window.innerHeight,
  );
  return place?.top ?? 0;
}

/* The panes also change without the window, by their handles and as one beside them closes. */
export function followPane(): void {
  const observer = new ResizeObserver(placeSheet);
  observer.observe(pagePane());
  observer.observe(mainScroll());
}

/* The menu, the sheet to resume a session and those of the deploys open without a draw of the page. A
   subscriber runs as the store changes, so the box is measured before they are drawn. */
export function followMenu(): void {
  DeploysStore.opened.subscribe(placeSheet);
  DeploysStore.asking.subscribe(placeSheet);
  LayoutStore.menuOpen.subscribe(placeSheet);
  ControlsStore.resumeSheet.subscribe(placeSheet);
}
