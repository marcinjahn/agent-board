/* The redraw: it brings all that the page shows up to date in one go, in a fixed order, and waits
   while it would take something from under the user's hands. */

import { dropCopyAdvice } from "./board-changes.ts";
import {
  focusOpenedRow,
  isInAnswerForm,
  isInOpenedRow,
} from "./components/opened-row.tsx";
import type { OverviewSnapshot } from "./components/overview.tsx";
import { readPageState } from "./components/page-states.tsx";
import { readHeader } from "./components/session-header.tsx";
import { rowElement } from "./components/tracked-row.ts";
import {
  applyControlParts,
  drawControlOf,
  drawSideBySide,
  fitColumns,
  rescaleTerminalSoon,
  showControl,
  showImageButton,
} from "./control-view.ts";
import { isInOverview, markCursor } from "./cursor.ts";
import { drawEndControl } from "./end-session.ts";
import { keyOf, refOf, rowKeyOf, rowOf } from "./item-place.ts";
import type { ItemRef } from "./item-place.ts";
import { inMotion } from "./movement.ts";
import { nameWindow } from "./needs-you.ts";
import { closeLostRow } from "./opened-row.ts";
import { readLists, withItemAnew, withTakenBack } from "./overview-lists.ts";
import {
  barHasFocus,
  changeOverview,
  drawBar,
  drawOverview,
  drawPage,
  drawParts,
  drawTogether,
  listScroll,
  measureBar,
  rememberPaneFocus,
  sessionListHasFocus,
  settleSessionList,
} from "./page.tsx";
import { keepPlace, measureFoot, noteRedraw, settleAfter } from "./place.ts";
import type { Keep } from "./place.ts";
import { followOpenedReport } from "./report-bodies.ts";
import * as PageLayout from "./rules/page-layout.ts";
import type { ShownViews } from "./rules/page-layout.ts";
import { viewOf } from "./rules/places.ts";
import * as SessionFollow from "./rules/session-follow.ts";
import type { HadFocus } from "./rules/session-follow.ts";
import { leaveLostPlace } from "./selected-session.ts";
import {
  controlState,
  currentSession,
  displayedTitle,
  itemsShown,
  listInSight,
} from "./sessions.ts";
import type { ListedSession } from "./sessions.ts";
import { placeSheet } from "./sheet-place.ts";
import { followOpenedStep } from "./step-work.ts";
import * as BoardStore from "./stores/board.ts";
import * as DeploysStore from "./stores/deploys.ts";
import * as DrawingStore from "./stores/drawing.ts";
import * as LayoutStore from "./stores/layout.ts";
import * as OpenedStore from "./stores/opened.ts";
import * as Remembered from "./stores/remembered.ts";
import * as SelectionStore from "./stores/selection.ts";
import { askForDetails } from "./view-details.ts";

/* Draws the page again now. The list of sessions keeps its scroll, which is put back once the page
   is complete, and moves only to show the row of a newly selected session. `keep` says what of the
   Overview keeps its place, see keepPlace(). */
export function redraw({ keep }: { keep: Keep } = { keep: true }): void {
  const top = listScroll();
  inMotion(() => {
    settleAfter(() => {
      noteRedraw();
      drawAll();
    }, keep);
    settleSessionList(top);
  });
}

/* Draws the page again, at once or as soon as nothing holds a redraw back. */
export function requestRedraw(): void {
  if (document.hidden || typingInLists() || DrawingStore.pressed.value) {
    DrawingStore.renderDeferred.value = true;
    if (!DrawingStore.pressed.value) drawTakenBack();
    return;
  }
  redraw();
}

/* All that the stores say of the page is drawn in one render. Only then comes what reads the page:
   it never sees it without its header or its lists, and the browser lays it out once. The terminal
   comes last, because one that opens takes its size from the room the measures leave it. */
function drawAll(): void {
  DrawingStore.renderDeferred.value = false;
  leaveLostPlace();
  const focus = rememberFocus();
  const followPanes = rememberPaneFocus();
  const session =
    (BoardStore.phase.value !== "loading" && currentSession()) || null;
  const deploys = DeploysStore.chosen.value;
  nameWindow(deploys ? "Deploys" : session && displayedTitle(session));
  const shown = viewsShown(session);
  const controlled = shown.control ? session : null;
  LayoutStore.shown.value = shown;
  const drawnParts = drawTogether(() => {
    drawPage({ arrangement: LayoutStore.arrangement.value, shown });
    applyControlParts(drawParts());
    const overview = readOverview(session, shown);
    DrawingStore.lists.value = overview.lists;
    DrawingStore.hiddenLists.value = overview.hiddenLists;
    const settleOpenedRow = closeLostRow(overview.lists);
    drawOverview(overview);
    const layoutChanged = drawSideBySide(shown.overview && shown.control);
    drawControlOf(controlled);
    showImageButton(controlled);
    const settleEndControl = drawEndControl();
    drawBar();
    return { layoutChanged, settleEndControl, settleOpenedRow };
  });
  const { layoutChanged, settleEndControl, settleOpenedRow } = drawnParts;
  const resized = fitColumns();
  leaveHidden();
  if (DrawingStore.lists.value) {
    markCursor();
    askForDetails();
  }
  followOpenedStep(DrawingStore.lists.value);
  followOpenedReport(DrawingStore.lists.value);
  dropCopyAdvice();
  measureBar();
  measureFoot();
  /* The bar of the places may have come or gone, which resizes no pane. */
  placeSheet();
  if (layoutChanged || resized) rescaleTerminalSoon();
  /* The kept board opens no terminal: its session may be over by now. */
  showControl(BoardStore.phase.value === "kept" ? null : controlled);
  settleEndControl();
  /* The bar says what the terminal does, which may just have been opened or closed. */
  drawBar();
  restoreFocus(focus);
  settleOpenedRow();
  followPanes();
}

function viewsShown(session: ListedSession | null): ShownViews {
  return PageLayout.views({
    arrangement: LayoutStore.arrangement.value,
    state: session && !session.unreadable ? controlState(session) : null,
    view: viewOf(SelectionStore.place.value),
    starting: !!session?.starting,
    terminalClosed: Remembered.terminalClosed.value,
    sessionsClosed: Remembered.sessionsClosed.value,
    fits: LayoutStore.fits.value,
  });
}

/* The parts around the terminal are to be chosen before, since they say whether there is a
   header. */
function readOverview(
  session: ListedSession | null,
  shown: ShownViews,
): OverviewSnapshot {
  const header = readHeader(session);
  const readable = session && !session.unreadable ? session : null;
  const listed = shown.overview && !session?.starting ? readable : null;
  const before = DrawingStore.lists.value;
  const hidden = DrawingStore.hiddenLists.value;
  const last = before ?? hidden;
  const state = listed ? null : readPageState(session);
  const inPlaceOfSession = listInSight() || DeploysStore.chosen.value;
  return {
    /* The Control view alone keeps the header. The deploys, and the sessions list as a page, leave
       room only for what the board says in their place. */
    hidden: shown.overview
      ? inPlaceOfSession && state === null
      : !header.content,
    header,
    state,
    lists: listed && readLists(listed, before, hidden),
    hiddenLists: !listed && readable && last?.sid === readable.id ? last : null,
  };
}

/* ---------- while a redraw waits ---------- */

/* Whether the focus is in a field of the lists, or of the row that is open by itself. The button of
   an answer's form counts: a redraw between the press and the click could take the form away with
   what was typed in it. */
function typingInLists(): boolean {
  const focused = document.activeElement;
  if (!focused || !(isInOverview(focused) || isInOpenedRow(focused)))
    return false;
  return (
    focused instanceof HTMLTextAreaElement ||
    (focused instanceof HTMLInputElement && focused.type === "text") ||
    isInAnswerForm(focused)
  );
}

/* Draws at once what the user has just done to an item, or what became of it. Where something holds
   the redraw back, only the item's own row and what counts it are drawn, and the rest waits. A field
   of the same item is no hold: what was typed there stays in the drafts. */
export function redrawItem(of: ItemRef): void {
  const focused = document.activeElement;
  /* The store may have the sheet closed already, with the draw that is to take it away. */
  const drawnOpen = DrawingStore.lists.value?.opened;
  const ofItem =
    rowElement(rowKeyOf(of))?.contains(focused) ||
    (isInOpenedRow(focused) && drawnOpen?.key === keyOf(of));
  if (!DrawingStore.pressed.value && (ofItem || !typingInLists())) {
    redraw();
    return;
  }
  DrawingStore.renderDeferred.value = true;
  const lists = DrawingStore.lists.value;
  const session = currentSession();
  if (!lists || !session || lists.sid !== session.id || of.sid !== session.id)
    return;
  const top = listScroll();
  const shown = LayoutStore.shown.value;
  inMotion(() => {
    keepPlace(() => {
      const focus = rememberFocus();
      const anew = withItemAnew(lists, session, of);
      DrawingStore.lists.value = anew;
      const settleOpenedRow = closeLostRow(anew);
      drawTogether(() => {
        changeOverview({ header: readHeader(session), lists: anew });
        drawPage({ arrangement: LayoutStore.arrangement.value, shown });
        drawBar();
      });
      followOpenedReport(anew);
      markCursor();
      restoreFocus(focus);
      settleOpenedRow();
    });
    settleSessionList(top);
  });
}

/* While the redraw waits, draws anew only the items whose tick or answer the session has taken back:
   such a row would go on saying that Claude has seen what it asks for again. What is typed on one of
   them stays in the drafts. */
function drawTakenBack(): void {
  const drawn = DrawingStore.lists.value;
  const session = currentSession();
  if (!drawn || !session || drawn.sid !== session.id) return;
  const items = itemsShown(session.id);
  const itemNow = (id: string) => items.find((item) => item.id === id) ?? null;
  const lists = withTakenBack(drawn, session, itemNow);
  if (!lists) return;
  keepPlace(() => {
    const focus = rememberFocus();
    DrawingStore.lists.value = lists;
    const settleOpenedRow = closeLostRow(lists);
    drawTogether(() => {
      changeOverview({ header: readHeader(session), lists });
      drawBar();
    });
    followOpenedReport(lists);
    markCursor();
    restoreFocus(focus);
    settleOpenedRow();
  });
}

/* Has a redraw that waits made up for once what held it back may be over. */
export function followHolds(): void {
  document.addEventListener("focusout", drawDeferredSoon);
  for (const type of [
    "mousedown",
    "mouseup",
    "mousemove",
    "pointercancel",
  ] as const)
    window.addEventListener(type, followPress, {
      capture: true,
      passive: true,
    });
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
    event instanceof MouseEvent
      ? { button: event.button, buttons: event.buttons }
      : {};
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

type Focus = HadFocus & { element: Element; inOpenedRow: boolean };

function rememberFocus(): Focus | null {
  const element = document.activeElement;
  if (
    !element ||
    !(
      isInOverview(element) ||
      isInOpenedRow(element) ||
      barHasFocus() ||
      sessionListHasFocus()
    )
  )
    return null;
  const row = rowOf(element);
  return {
    element,
    inOpenedRow: isInOpenedRow(element),
    id: element.id,
    row: row && row.id,
    item: row && keyOf(refOf(row)),
  };
}

/* An element that is hidden with its place has the focus until the browser lays the page out, and
   would take keys until then. */
function leaveHidden(): void {
  const focused = document.activeElement;
  if (
    focused instanceof HTMLElement &&
    isInOverview(focused) &&
    focused.closest("[hidden]")
  )
    focused.blur();
}

/* An element that stays may have been disabled, and then it does not keep the focus either. */
function restoreFocus(had: Focus | null): void {
  if (
    !had ||
    (document.activeElement === had.element && !isDisabled(had.element))
  )
    return;
  const id = SessionFollow.focusAfter(had, (id) => {
    const element = document.getElementById(id);
    const row = element && rowOf(element);
    return (
      element && {
        item: row && keyOf(refOf(row)),
        disabled: isDisabled(element),
      }
    );
  });
  if (id) document.getElementById(id)?.focus({ preventScroll: true });
  else if (had.inOpenedRow && OpenedStore.opened.value) focusOpenedRow();
}

function isDisabled(element: Element): boolean {
  return element.matches(":disabled");
}
