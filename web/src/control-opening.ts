/* The ways from the Decisions view to the terminal of its session. */

import { closeControlView } from "./layout.ts";
import { SESSION_GONE } from "./notices.ts";
import { pageScript } from "./page-script.ts";
import { setNote } from "./page.tsx";
import { hasBesideTerminal, sessionOf } from "./sessions.ts";
import * as LayoutStore from "./stores/layout.ts";
import * as TerminalStore from "./stores/terminal.ts";

/* Gives the keyboard to the terminal beside the Decisions view, which opens if it is closed; false
   when there is none there. */
export function focusBesideTerminal(): boolean {
  if (!hasBesideTerminal()) return false;
  if (LayoutStore.shown.value.rail) closeControlView(false);
  if (!TerminalStore.terminal.value) return false;
  TerminalStore.terminal.value.term.focus();
  return true;
}

/* The Control view of the session that a mirrored item's row was drawn from. Beside the Decisions
   view the terminal is in view already, so opening it means going there. */
export function openControlOf(sid: string): void {
  if (!sessionOf(sid)) {
    setNote(SESSION_GONE);
    return;
  }
  pageScript().openSession(sid, "control");
  focusBesideTerminal();
}
