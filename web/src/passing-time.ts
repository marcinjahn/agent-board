/* What changes on the page by time alone. */

import { readAddresses } from "./addresses.ts";
import { drawTimeLabels, sessionStatesChanged } from "./page.tsx";
import { keepPlace } from "./place.ts";
import { requestRedraw } from "./redraw.ts";
import * as BoardStore from "./stores/board.ts";

const EVERY_MS = 30000;

export function followTime(): void {
  setInterval(() => {
    drawTimes();
    if (BoardStore.phase.value !== "loading" && sessionStatesChanged())
      requestRedraw();
    readAddresses();
  }, EVERY_MS);
  /* No other draw brings the times of rows that stay as they are up to date. */
  document.addEventListener("visibilitychange", drawTimes);
}

function drawTimes(): void {
  if (!document.hidden) keepPlace(drawTimeLabels);
}
