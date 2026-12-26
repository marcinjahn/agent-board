/* The redraw: it brings all that the page shows up to date in one go, in a fixed order, and waits
   while it would take something from under the user's hands. */

import { dropCopyAdvice } from "./board-changes.ts";
import type { DecisionsSnapshot } from "./components/decisions-view.tsx";
import { readPageState } from "./components/page-states.tsx";
import { readHeader } from "./components/session-header.tsx";
import { isInDecisions, markCursor } from "./cursor.ts";
import { readLists, withTakenBack } from "./decisions-lists.ts";
import { itemAt, keyOf, refOf, rowOf } from "./item-place.ts";
import { pageScript } from "./page-script.ts";
import {
  barHasFocus,
  drawBar,
  drawDecisions,
  drawPage,
  drawParts,
  drawTakenBackLists,
  listScroll,
  measureBar,
  placeStartForm,
  sessionListHasFocus,
  settleSessionList,
} from "./page.tsx";
import { keepPlace, noteRedraw, settleAfter } from "./place.ts";
import * as PageLayout from "./rules/page-layout.ts";
import type { ControlParts, ShownViews } from "./rules/page-layout.ts";
import * as SessionFollow from "./rules/session-follow.ts";
import type { HadFocus } from "./rules/session-follow.ts";
import { controlState, currentSession } from "./sessions.ts";
import type { ListedSession } from "./sessions.ts";
import * as BoardStore from "./stores/board.ts";
import * as DrawingStore from "./stores/drawing.ts";
import * as LayoutStore from "./stores/layout.ts";
import * as Remembered from "./stores/remembered.ts";
import * as SelectionStore from "./stores/selection.ts";
import { askForDetails } from "./view-details.ts";

/* What a redraw does to the Control view, in this order. */
export type ControlSteps = {
  /** Shows and hides the parts around the terminal, without measuring. */
  showParts(parts: ControlParts): void;
  /** Lays the two views out side by side or not, and says whether that or a width changed. */
  showSideBySide(on: boolean): boolean;
  /** Shows the Control view of a session, or none, with its terminal. */
  show(session: ListedSession | null): void;
};

let controlSteps: ControlSteps | null = null;

/* Handed over once, before the first redraw, by what draws the Control view. */
export function followRedraws(steps: ControlSteps): void {
  controlSteps = steps;
}

function control(): ControlSteps {
  if (!controlSteps) throw new Error("a redraw came before the Control view was there");
  return controlSteps;
}

/* Draws the page again now. The list of sessions keeps its scroll, which is put back once the page
   is complete, and moves only to show the row of a newly selected session. Without `keep` the rows
   may move, for a change that the user makes to them. */
export function redraw({ keep }: { keep: boolean } = { keep: true }): void {
  const top = listScroll();
  settleAfter(() => {
    noteRedraw();
    drawAll();
  }, keep);
  settleSessionList(top);
}

/* Draws the page again, at once or as soon as nothing holds a redraw back. */
export function requestRedraw(): void {
  if (document.hidden || typingInDecisions() || DrawingStore.pressed.value) {
    DrawingStore.renderDeferred.value = true;
    if (!DrawingStore.pressed.value) drawTakenBack();
    return;
  }
  redraw();
}

/* Everything the page shows is brought up to date before anything is measured, so no layout ever
   sees the page without its header or its lists. The Control view comes last, because a terminal
   that opens takes its size from the room the measures leave it. */
function drawAll(): void {
  DrawingStore.renderDeferred.value = false;
  const focus = rememberFocus();
  const session = (BoardStore.phase.value === "ready" && currentSession()) || null;
  const shown = viewsShown(session);
  LayoutStore.shown.value = shown;
  /* Only under the bar is the list a page that can be open. */
  if (LayoutStore.arrangement.value !== "phone") LayoutStore.pageOpen.value = false;
  drawPage({ arrangement: LayoutStore.arrangement.value, shown });
  control().showParts(drawParts());
  const decisions = readDecisions(session, shown);
  DrawingStore.lists.value = decisions.lists;
  drawDecisions(decisions);
  const layoutChanged = control().showSideBySide(shown.decisions && shown.control);
  if (decisions.lists) {
    markCursor();
    askForDetails();
  }
  dropCopyAdvice();
  measureBar();
  placeStartForm();
  if (layoutChanged) pageScript().rescaleTerminalSoon();
  control().show(shown.control ? session : null);
  drawBar();
  restoreFocus(focus);
}

function viewsShown(session: ListedSession | null): ShownViews {
  if (!session || "unreadable" in session)
    return { decisions: true, control: false, rail: false, switcher: false };
  return PageLayout.views({
    wide: LayoutStore.arrangement.value === "desk",
    state: controlState(session),
    view: SelectionStore.view.value,
    starting: !!session.starting,
    terminalClosed: Remembered.terminalClosed.value,
  });
}

/* The parts around the terminal are to be chosen before, since they say what form the header has. */
function readDecisions(session: ListedSession | null, shown: ShownViews): DecisionsSnapshot {
  const header = readHeader(session, shown);
  const listed = session && !session.unreadable && shown.decisions ? session : null;
  return {
    /* The Control view alone keeps the header. */
    hidden: !shown.decisions && !header.content,
    header,
    state: listed ? null : readPageState(session),
    lists: listed && readLists(listed, DrawingStore.lists.value),
  };
}

/* ---------- while a redraw waits ---------- */

/* The button of an answer's form counts: a redraw between the press and the click could take the
   form away with what was typed in it. */
function typingInDecisions(): boolean {
  const focused = document.activeElement;
  if (!focused || !isInDecisions(focused)) return false;
  return (
    focused instanceof HTMLTextAreaElement ||
    (focused instanceof HTMLInputElement && focused.type === "text") ||
    !!focused.closest("form.answer")
  );
}

/* While the redraw waits, draws anew only the rows whose tick the session has taken back: such a row
   would go on saying that Claude has seen what it asks for again. The row of an action has no text
   field, so nothing typed is lost with it. */
function drawTakenBack(): void {
  const drawn = DrawingStore.lists.value;
  const session = currentSession();
  if (!drawn || !session || drawn.sid !== session.id) return;
  const lists = withTakenBack(drawn, session, (id) => itemAt({ sid: drawn.sid, id }));
  if (!lists) return;
  keepPlace(() => {
    const focus = rememberFocus();
    DrawingStore.lists.value = lists;
    drawTakenBackLists(lists);
    restoreFocus(focus);
  });
}

/* Has a redraw that waits made up for once what held it back may be over. */
export function followHolds(): void {
  document.addEventListener("focusout", drawDeferredSoon);
  for (const type of ["mousedown", "mouseup", "mousemove", "pointercancel"] as const)
    window.addEventListener(type, followPress, { capture: true, passive: true });
  /* Not captured: that would also bring the blur of every field. */
  window.addEventListener("blur", followPress);
}

/* The timer lets the focus reach the next field, and the click that follows a release its control,
   before the redraw. */
function drawDeferredSoon(): void {
  setTimeout(() => {
    if (DrawingStore.renderDeferred.value) requestRedraw();
  }, 0);
}

function followPress(event: Event): void {
  const { type, target } = event;
  const before = DrawingStore.pressed.value;
  const buttons =
    event instanceof MouseEvent ? { button: event.button, buttons: event.buttons } : {};
  DrawingStore.pressed.value = SessionFollow.pressed(before, {
    type,
    ...buttons,
    onControl:
      target instanceof Element &&
      !!target.closest("button, a, input, textarea, select, label, summary"),
  });
  if (before && !DrawingStore.pressed.value) drawDeferredSoon();
}

/* ---------- the focus over a redraw ---------- */

type Focus = HadFocus & { element: Element };

function rememberFocus(): Focus | null {
  const element = document.activeElement;
  if (!element || !(isInDecisions(element) || barHasFocus() || sessionListHasFocus()))
    return null;
  const row = rowOf(element);
  return {
    element,
    id: element.id,
    row: row && row.id,
    item: row && keyOf(refOf(row)),
  };
}

/* An element that stays may have been disabled, and then it does not keep the focus either. */
function restoreFocus(had: Focus | null): void {
  if (!had || (document.activeElement === had.element && !isDisabled(had.element))) return;
  const id = SessionFollow.focusAfter(had, (id) => {
    const element = document.getElementById(id);
    const row = element && rowOf(element);
    return element && { item: row && keyOf(refOf(row)), disabled: isDisabled(element) };
  });
  if (id) document.getElementById(id)?.focus({ preventScroll: true });
}

function isDisabled(element: Element): boolean {
  return element.matches(":disabled");
}
