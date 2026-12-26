/* What changes on the page by time alone. */

import { readAddresses } from "./addresses.ts";
import { drawTimeLabels, sessionStatesChanged } from "./page.tsx";
import { keepPlace } from "./place.ts";
import { requestRedraw } from "./redraw.ts";
import * as BoardStore from "./stores/board.ts";

const EVERY_MS = 30000;

export function followTime(): void {
  setInterval(() => {
    if (!document.hidden) keepPlace(drawTimeLabels);
    if (BoardStore.phase.value === "ready" && sessionStatesChanged()) requestRedraw();
    readAddresses();
  }, EVERY_MS);
}
