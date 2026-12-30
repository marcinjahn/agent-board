/* Whether the host is there to take what the user does, which every control that writes and every
   function that starts a write asks first. */

import * as BoardStore from "./stores/board.ts";

/* Why such a control cannot be pressed meanwhile. */
export const NOT_REACHED = "The host is not reached.";

/* The board was read, and the last read of it did not fail. */
export function hostReached(): boolean {
  return BoardStore.phase.value === "ready" && !BoardStore.offline.value;
}
