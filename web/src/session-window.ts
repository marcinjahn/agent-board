/* Opening a terminal window for a running session from its menu. */

import { hostReached } from "./host-reached.ts";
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
  if (SelectionStore.windowsOpening.value[sid] || !hostReached()) return;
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
  if (!reply) return failure("Could not reach the board. Try again.");
  if (!reply.ok) {
    const error = str((reply.body as Partial<Refusal> | null)?.error);
    return failure(error || "HTTP " + reply.status);
  }
  const window = (reply.body as Partial<SessionWindowReply> | null)?.window;
  const outcome = window?.outcome;
  return {
    look:
      outcome === "waiting" || outcome === "alreadyOpen" ? "notice" : "plain",
    /* A server from before says nothing of the window. */
    words: str(window?.says) || "A window opened on the desktop",
    names: [
      window?.output,
      window?.fallback?.used,
      window?.fallback?.configured,
    ]
      .map(str)
      .filter(Boolean),
  };
}

function failure(words: string): Omit<WindowSaid, "sid"> {
  return { look: "failure", words, names: [] };
}

const IN_A_WORD = /[\p{L}\p{N}_-]/u;

/* `words` cut at every place where one of `names` stands as a whole word, the longest name first.
   The names are at the odd indexes, and the parts together are `words`. */
export function splitAtNames(words: string, names: string[]): string[] {
  const longestFirst = names
    .filter(Boolean)
    .sort((one, other) => other.length - one.length);
  const parts: string[] = [];
  let taken = 0;
  let at = 0;
  while (at < words.length) {
    const name = longestFirst.find(
      (name) =>
        words.startsWith(name, at) &&
        !IN_A_WORD.test(words.charAt(at - 1)) &&
        !IN_A_WORD.test(words.charAt(at + name.length)),
    );
    if (!name) {
      at += 1;
      continue;
    }
    parts.push(words.slice(taken, at), name);
    taken = at += name.length;
  }
  parts.push(words.slice(taken));
  return parts;
}
