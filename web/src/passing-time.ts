/* What changes on the page by time alone. */

import { readAddresses } from "./addresses.ts";
import { pageScript } from "./page-script.ts";
import { drawTimeLabels, sessionStatesChanged } from "./page.tsx";
import * as BoardStore from "./stores/board.ts";

const EVERY_MS = 30000;

export function followTime(): void {
  setInterval(() => {
    if (!document.hidden)
      pageScript().keepPlace(() => {
        pageScript().writeTimeLabels();
        drawTimeLabels();
      });
    if (BoardStore.phase.value === "ready" && sessionStatesChanged()) pageScript().requestRedraw();
    readAddresses();
  }, EVERY_MS);
}
