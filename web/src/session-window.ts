/* Opening a terminal window for a running session from its menu. */

import { closeSessionMenu } from "./page.tsx";
import type { Refusal } from "./payloads.ts";
import { redraw, requestRedraw } from "./redraw.ts";
import { str } from "./rules/notification-rules.ts";
import { sendForReply, sessionPath } from "./server.ts";
import { drop, put } from "./stores/keyed.ts";
import * as LayoutStore from "./stores/layout.ts";
import * as SelectionStore from "./stores/selection.ts";

/* The menu closes once the window is there; otherwise it says why there is none, unless it was
   closed in the meantime. */
export async function openSessionWindow(sid: string): Promise<void> {
  if (SelectionStore.windowsOpening.value[sid]) return;
  SelectionStore.windowFailed.value = null;
  put(SelectionStore.windowsOpening, sid, true);
  redraw();
  const reply = await sendForReply(sessionPath(sid) + "/window", {}).catch(
    () => null,
  );
  drop(SelectionStore.windowsOpening, sid);
  if (LayoutStore.menuOpen.value && SelectionStore.sid.value === sid) {
    if (reply?.ok) closeSessionMenu();
    else
      SelectionStore.windowFailed.value = {
        sid,
        words: reply
          ? str((reply.body as Partial<Refusal> | null)?.error) ||
            "HTTP " + reply.status
          : "Could not reach the board. Try again.",
      };
  }
  requestRedraw();
}
