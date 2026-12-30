/* The ways from the Overview to its session: the terminal, and the message box in sight. */

import { controlMessageBox } from "./components/control-view.tsx";
import { overviewMessageBox } from "./components/overview-foot.tsx";
import { focusIfSeen } from "./focus.ts";
import { closeControlView } from "./layout.ts";
import { SESSION_GONE } from "./notices.ts";
import { openSession } from "./open-session.ts";
import { setNote } from "./page.tsx";
import { hasBesideTerminal, sessionOf } from "./sessions.ts";
import * as LayoutStore from "./stores/layout.ts";
import * as TerminalStore from "./stores/terminal.ts";

/* Gives the keyboard to the terminal beside the Overview, which opens if it is closed; false
   when there is none there. */
export function focusBesideTerminal(): boolean {
  if (!hasBesideTerminal()) return false;
  if (LayoutStore.shown.value.controlRail) closeControlView(false);
  if (!TerminalStore.terminal.value) return false;
  TerminalStore.terminal.value.term.focus();
  return true;
}

/* Gives the keyboard to the message box, of which one at most is in sight: at the foot of the
   Overview, or in the Control view beside it. False when there is none, and on a phone. */
export function focusMessageBox(): boolean {
  if (LayoutStore.arrangement.value !== "desk") return false;
  const box = overviewMessageBox() ?? controlMessageBox();
  return focusIfSeen(box && box.field);
}

/* The Control view of the session that a mirrored item's row was drawn from. Beside the
   Overview the terminal is in view already, so opening it means going there. */
export function openControlOf(sid: string): void {
  if (!sessionOf(sid)) {
    setNote(SESSION_GONE);
    return;
  }
  openSession(sid, "control");
  focusBesideTerminal();
}
