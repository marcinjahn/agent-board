/* The Control view: which session it shows, what stands around its terminal, and what its bar
   says. */

import { showFrame, terminalFrame } from "./components/terminal-frame.tsx";
import type { ControlSnapshot } from "./components/control-view.tsx";
import { focusCursor, rowsInSight } from "./cursor.ts";
import { BEING_READ, hostReached, NOT_REACHED } from "./host-reached.ts";
import {
  dropPendingImages,
  fitImageStatus,
  placePendingImages,
} from "./images.ts";
import { sizeColumns } from "./layout.ts";
import {
  imagesLeftBehind,
  putImagesBack,
  sizeMessageBox,
} from "./message-box.ts";
import {
  cutStrandedAdjustment,
  drawBar,
  drawControl,
  drawHandleValues,
} from "./page.tsx";
import type { ControlParts } from "./rules/page-layout.ts";
import type { RowMark } from "./rules/row-marks.ts";
import * as SessionFollow from "./rules/session-follow.ts";
import {
  controlLive,
  controlState,
  currentSession,
  displayedTitle,
  startingOver,
  whyNoTerminal,
} from "./sessions.ts";
import type { ListedSession } from "./sessions.ts";
import * as BoardStore from "./stores/board.ts";
import * as DrawingStore from "./stores/drawing.ts";
import * as ImageStore from "./stores/images.ts";
import * as LayoutStore from "./stores/layout.ts";
import * as SelectionStore from "./stores/selection.ts";
import * as TerminalStore from "./stores/terminal.ts";
import type { OpenTerminal } from "./stores/terminal.ts";
import { closeTerminal, openTerminal } from "./terminal.ts";
import { rescaleTerminal } from "./terminal-room.ts";

/* The marks of what the Control bar says; `none` is for a session without a connection. */
export const CONTROL_MARKS = {
  connected: { drawing: "disc", tone: "good" },
  connecting: { drawing: "small-ring", tone: "idle" },
  reconnecting: { drawing: "small-ring", tone: "idle" },
  none: { drawing: "small-ring", tone: "faint" },
} as const satisfies Record<string, RowMark>;

export function showControlState(text: string, mark: RowMark): void {
  TerminalStore.stateLine.value = text;
  drawControl({ state: { text, mark } });
}

/* Draws what the Control view says of the session it is to show, of which a hint is all there is
   without a terminal. The terminal follows with showControl(), once all else is drawn. */
export function drawControlOf(session: ListedSession | null): void {
  const kept = BoardStore.phase.value === "kept";
  drawControl({
    shown: !!session,
    hint: hintOf(session),
    live: !!session && !kept && controlState(session) === "live",
    attachName: attachNameOf(session),
  });
  /* The session's menu shows this line also with no Control view. */
  if (!session) showControlState("", CONTROL_MARKS.none);
}

/* Draws what a read of the board that just failed changes in the Control view. */
export function drawHostAway(): void {
  const session = LayoutStore.shown.value.control ? currentSession() : null;
  drawControl({ hint: hintOf(session ?? null), inputs: inputsNow() });
}

/* What stands in place of the terminal, or "" where the terminal does. */
function hintOf(session: ListedSession | null): string {
  if (!session) return "";
  const why = whyNoTerminal(session);
  if (why || BoardStore.phase.value !== "kept") return why;
  return BoardStore.offline.value ? NOT_REACHED : BEING_READ;
}

/* The name by which a terminal joins a starting session that no window shows, else "". */
function attachNameOf(session: ListedSession | null): string {
  if (!session?.starting || !session.withoutWindow) return "";
  return startingOver(session.id) ? "" : displayedTitle(session);
}

/* Whether the Control view shows `session`, and in the state it is in. */
function isControlled(session: ListedSession | null): boolean {
  return (
    (session?.id ?? null) === TerminalStore.controlSid.value &&
    (session && controlState(session)) === TerminalStore.controlState.value
  );
}

/* The one place the Control view is told which session it shows and in what state. While both
   stay the same a refresh leaves what is inside untouched. */
export function showControl(session: ListedSession | null): void {
  if (isControlled(session)) return;
  const sid = session ? session.id : null;
  const state = session ? controlState(session) : null;
  /* Read before the old terminal is removed, which takes the focus with it. */
  const takeOver = SessionFollow.terminalSwitch({
    state,
    from: SelectionStore.handOver.value,
    shown: TerminalStore.controlSid.value,
    focusInTerminal: terminalFrame().contains(document.activeElement),
  });
  SelectionStore.handOver.value = null;
  const shownBefore = TerminalStore.controlSid.value;
  const images = TerminalStore.imagesLeft.value;
  TerminalStore.controlSid.value = sid;
  TerminalStore.controlState.value = state;
  closeTerminal();
  if (!takeOver.keepMessage) {
    TerminalStore.imagesLeft.value = sid ? null : imagesLeftBehind(shownBefore);
    dropPendingImages();
  }
  /* Before the terminal opens, which takes its size from the room this leaves. */
  drawControl({ messageSid: state === "live" ? sid : null });
  if (!takeOver.keepMessage && state === "live" && images?.sid === sid)
    putImagesBack(images);
  cancelAnimationFrame(opening);
  /* Only where drawn lists have just given way to the Control view is there a switch to show first. */
  if (shownBefore === null && DrawingStore.hiddenLists.value)
    openOnceShown(takeOver.focus);
  else openShown(takeOver.focus);
}

let opening = 0;

/* Lets the browser show the view that was switched to before the terminal takes its time to open.
   The callback of the first frame still runs before that frame is shown. A page out of sight gets no
   frames, but the browser keeps the callback: the terminal opens once the page is seen again. */
function openOnceShown(focus: boolean): void {
  opening = requestAnimationFrame(() => {
    opening = requestAnimationFrame(() => {
      openShown(focus);
      drawBar();
    });
  });
}

/* Opens the terminal of the session that the Control view shows, if that has one. */
function openShown(focus: boolean): void {
  const sid = TerminalStore.controlSid.value;
  if (sid && TerminalStore.controlState.value === "live")
    TerminalStore.terminal.value = openTerminal(sid);
  showTerminalKeys();
  if (focus) TerminalStore.terminal.value?.term.focus();
}

/* The button that adds images is there for a session that takes them. */
export function showImageButton(session: ListedSession | null): void {
  const limits = BoardStore.images.value;
  drawControl({
    takesImages: !!limits && session?.images === true,
    accept: limits ? limits.types.join(",") : "",
  });
}

/* What the parts that send need to know: whether `open` takes what is sent, which it does not while
   the host does not answer, and what goes on with the images. */
export function inputsNow(
  open: OpenTerminal | null = TerminalStore.terminal.value,
): ControlSnapshot["inputs"] {
  return {
    connected: !!open?.connected && hostReached(),
    sending: ImageStore.sending.value,
    preparing: !!ImageStore.intake.value?.isBusy(),
  };
}

/* ---------- the parts around the terminal ---------- */

/* Shows and hides what surrounds the terminal as PageLayout.controlParts says, which
   LayoutStore.parts keeps and by which the header is drawn. It measures nothing. */
export function applyControlParts(parts: ControlParts): void {
  const live = controlLive();
  showFrame(parts.frame && live);
  drawControl({ messageBox: parts.messageBox && live, keyRow: parts.keyRow });
}

/* Has everything below the bar follow the room it has, in the next frame. */
export function rescaleTerminalSoon(): void {
  requestAnimationFrame(() => {
    if (LayoutStore.terminalGivesWay.value) sizeMessageBox();
    else placePendingImages();
    const open = TerminalStore.terminal.value;
    if (open) {
      rescaleTerminal(open);
      open.size.roomChanged();
    }
    /* After the frame has its height, which outside the compact view moves the line. */
    fitImageStatus();
    drawHandleValues();
  });
}

/* ---------- the views side by side ---------- */

/* Says whether the layout changed. The columns are to be fitted to it once it is drawn. */
export function drawSideBySide(on: boolean): boolean {
  const changed = on !== LayoutStore.sideBySide.value;
  LayoutStore.sideBySide.value = on;
  drawControl({ beside: on });
  if (changed) showTerminalKeys();
  return changed;
}

/* Says whether the widths of the columns changed. */
export function fitColumns(): boolean {
  cutStrandedAdjustment();
  return sizeColumns();
}

/* Side by side, the keyboard goes to the terminal only after the `i` key or a click, and the
   terminal is not a stop of Tab; the hint in the Control bar says which way the focus goes
   next. */
export function showTerminalKeys(): void {
  const open = TerminalStore.terminal.value;
  const beside = LayoutStore.sideBySide.value;
  const input = open?.term.textarea;
  if (input) {
    if (beside) input.tabIndex = -1;
    else input.removeAttribute("tabindex");
  }
  const next = TerminalStore.terminalFocused.value ? "leave" : "reach";
  drawControl({ keys: beside && open ? next : null });
}

/* The chord that leaves the terminal puts the focus on the Overview half. */
export function leaveTerminal(open: OpenTerminal): void {
  if (rowsInSight().length) focusCursor();
  else open.term.blur();
}
