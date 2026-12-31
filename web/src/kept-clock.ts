/* The `now` of the rules for what counts on something read from the server, by what it was read
   with. None of this redraws anything: the time labels are drawn anew when the host goes away and
   when it answers again. */

import { countedAt } from "./rules/host-away.ts";
import * as BoardStore from "./stores/board.ts";
import * as DeploysStore from "./stores/deploys.ts";
import * as KeptBoardStore from "./stores/kept-board.ts";
import * as StepWorkStore from "./stores/step-work.ts";

/* Whether what is on the page stands without the host: it does not answer, or the board is still the
   kept one. */
export function drawnWithoutHost(): boolean {
  return BoardStore.offline.peek() || KeptBoardStore.drawnFrom.peek() !== null;
}

const countedNow = (readAt: number | null) =>
  countedAt(Date.now(), drawnWithoutHost(), readAt);

export const boardNow = () =>
  countedNow(KeptBoardStore.drawnFrom.peek() ?? BoardStore.lastRead.peek());

export const deploysNow = () => countedNow(DeploysStore.readAt.peek());

export const timelineNow = () =>
  countedNow(StepWorkStore.timelineReadAt.peek());
