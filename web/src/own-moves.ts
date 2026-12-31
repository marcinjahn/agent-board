/* The reader's own way from one session or place to another. */

import { markArrival } from "./frame.ts";
import * as DeploysStore from "./stores/deploys.ts";
import * as SelectionStore from "./stores/selection.ts";

/* Makes the move, which redraws the page before it returns, and has what came with it fade in. A
   change that the board brings is not made through here. */
export function moveTo(move: () => void): void {
  const before = whereNow();
  move();
  const after = whereNow();
  if (after.sid !== before.sid || after.deploys !== before.deploys)
    markArrival(after.sid === null && !after.deploys ? "list" : "session");
  else if (after.place !== before.place) markArrival("place");
}

function whereNow() {
  return {
    sid: SelectionStore.sid.value,
    place: SelectionStore.place.value,
    deploys: DeploysStore.chosen.value,
  };
}
