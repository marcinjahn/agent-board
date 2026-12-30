/* Opening a terminal window for a running session from its menu. */

import type { Refusal, SessionWindowReply } from "./payloads.ts";
import { redraw, requestRedraw } from "./redraw.ts";
import { str } from "./rules/notification-rules.ts";
import { sendForReply, sessionPath } from "./server.ts";
import type { Reply } from "./server.ts";
import { drop, put } from "./stores/keyed.ts";
import * as LayoutStore from "./stores/layout.ts";
import * as SelectionStore from "./stores/selection.ts";
import type { WindowSaid } from "./stores/selection.ts";

/* The menu stays open and says what became of the press, unless it was closed in the meantime. */
export async function openSessionWindow(sid: string): Promise<void> {
  if (SelectionStore.windowsOpening.value[sid]) return;
  SelectionStore.windowSaid.value = null;
  put(SelectionStore.windowsOpening, sid, true);
  redraw();
  const reply = await sendForReply(sessionPath(sid) + "/window", {}).catch(
    () => null,
  );
  drop(SelectionStore.windowsOpening, sid);
  if (LayoutStore.menuOpen.value && SelectionStore.sid.value === sid)
    SelectionStore.windowSaid.value = { sid, ...said(reply) };
  requestRedraw();
}

function said(reply: Reply | null): Omit<WindowSaid, "sid"> {
  if (!reply)
    return { look: "failure", words: "Could not reach the board. Try again." };
  if (!reply.ok) {
    const error = str((reply.body as Partial<Refusal> | null)?.error);
    return { look: "failure", words: error || "HTTP " + reply.status };
  }
  const window = (reply.body as Partial<SessionWindowReply> | null)?.window;
  const outcome = window?.outcome;
  return {
    look:
      outcome === "waiting" || outcome === "alreadyOpen" ? "notice" : "plain",
    /* A server from before says nothing of the window. */
    words: str(window?.says) || "A window opened on the desktop",
  };
}
