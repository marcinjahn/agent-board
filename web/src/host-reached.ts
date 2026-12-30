/* Whether the host is there to take what the user does, which every control that writes and every
   function that starts a write asks first. */

import * as BoardStore from "./stores/board.ts";

/* Why such a control cannot be pressed meanwhile. */
export const NOT_REACHED = "The host is not reached.";

/* Said over the kept board while the first read of the board is under way. */
const BEING_READ = "The board is being read.";

/* The board was read, and the last read of it did not fail. */
export function hostReached(): boolean {
  return BoardStore.phase.value === "ready" && !BoardStore.offline.value;
}

/* What the page says while it is not. */
export function whyNotReached(): string {
  return BoardStore.offline.value ? NOT_REACHED : BEING_READ;
}
