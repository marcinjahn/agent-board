/* Asking the server what can be done with each session. The answer costs it more than the board does,
   so it is asked for less often. */

import type { SessionControlsReply } from "./payloads.ts";
import { requestRedraw } from "./redraw.ts";
import { getForReply } from "./server.ts";
import type { Reply } from "./server.ts";
import * as BoardStore from "./stores/board.ts";
import * as ControlsStore from "./stores/session-controls.ts";

const REPEAT_MS = 10000;
/* How long a server that knows no session controls is left alone. */
const ABSENT_MS = 60000;
/* A request without an answer for this long is given up, so that it holds up no later one. */
const GIVE_UP_MS = 20000;

type Asked = { at: number; board: string | null; request: AbortController };

let last: Asked | null = null;
let underWay = false;
let absentSince: number | null = null;
/* A press was made while a request was on its way, whose answer may be from before the press. */
let askAnew = false;

/* Asks if the board on the page has changed since the last time, or that is long ago. */
export function readSessionControls(): void {
  const isDue =
    !last ||
    last.board !== BoardStore.shownBoard.value ||
    Date.now() - last.at >= REPEAT_MS;
  if (isDue && !isHeldUp()) void ask();
}

/* Asks after a press of the user's, at once or as soon as the request on its way is over. */
export function readSessionControlsAnew(): void {
  if (isHeldUp()) askAnew = underWay;
  else void ask();
}

function isHeldUp(): boolean {
  const now = Date.now();
  if (absentSince !== null && now - absentSince < ABSENT_MS) return true;
  return underWay && !!last && now - last.at < GIVE_UP_MS;
}

async function ask(): Promise<void> {
  last?.request.abort();
  const asked: Asked = {
    at: Date.now(),
    board: BoardStore.shownBoard.value,
    request: new AbortController(),
  };
  last = asked;
  underWay = true;
  askAnew = false;
  const reply = await getForReply(
    "session-controls",
    asked.request.signal,
  ).catch(() => null);
  if (last !== asked) return;
  underWay = false;
  if (reply) take(reply);
  if (askAnew) readSessionControlsAnew();
}

function take(reply: Reply): void {
  absentSince = reply.status === 404 ? Date.now() : null;
  if (absentSince !== null) show(null);
  else if (reply.ok) {
    const { sessions } = (reply.body ?? {}) as Partial<SessionControlsReply>;
    if (sessions && typeof sessions === "object") show(sessions);
  }
}

/* Null for a server that knows none. */
function show(controls: SessionControlsReply["sessions"] | null): void {
  const before = ControlsStore.controls.value;
  const absent = controls === null;
  if (
    absent === ControlsStore.controlsAbsent.value &&
    JSON.stringify(controls) === JSON.stringify(before)
  )
    return;
  ControlsStore.controls.value = controls;
  ControlsStore.controlsAbsent.value = absent;
  requestRedraw();
}
