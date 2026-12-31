/* Works out from the page's own measures how the window is arranged and how wide its columns
   are. */

import { rescaleTerminalSoon } from "./control-view.ts";
import { cssValue } from "./css-values.ts";
import { markArrival, writeColumnWidths, writeCompactView } from "./frame.ts";
import { tellHistory } from "./page-history.ts";
import { keepPlace } from "./place.ts";
import { redraw } from "./redraw.ts";
import * as PageLayout from "./rules/page-layout.ts";
import type {
  Arrangement,
  ClosingPane,
  ControlParts,
  DividerValues,
  View,
} from "./rules/page-layout.ts";
import { overviewPlace } from "./rules/places.ts";
import type { Place } from "./rules/places.ts";
import {
  chooseOnKeptBoard,
  chooseSession,
  rememberPlace,
} from "./selected-session.ts";
import { controlLive, currentSession } from "./sessions.ts";
import * as BoardStore from "./stores/board.ts";
import * as DrawingStore from "./stores/drawing.ts";
import * as LayoutStore from "./stores/layout.ts";
import type {
  Adjustment,
  ColumnHandle,
  HandleId,
  HandleRules,
} from "./stores/layout.ts";
import * as Remembered from "./stores/remembered.ts";
import * as SelectionStore from "./stores/selection.ts";
import { sizeTerminalFont } from "./terminal-look.ts";
import { terminalColumns } from "./terminal-room.ts";

export const finePointer = matchMedia("(pointer: fine)");

/* ---------- the arrangement ---------- */

/* How the window as it now is has to be arranged, by the safe areas last read. The layout store takes
   up a new arrangement only in updateLayout(). */
export function arrangementNow(): Arrangement {
  return PageLayout.arrangement(window.innerWidth, {
    ...LayoutStore.measures.value,
    insets: LayoutStore.viewportSeen.value?.insets,
  });
}

/* Draws the page again when the arrangement changes, or whether all panes fit. */
export function updateLayout(): void {
  const { frameSides, cellWidth } = sizeTerminalFont();
  const measures = {
    handle: parseFloat(cssValue("--handle")),
    rail: parseFloat(cssValue("--rail-width")),
    frameSides,
    cellWidth,
    insets: LayoutStore.viewportSeen.value?.insets ?? 0,
  };
  LayoutStore.measures.value = measures;
  const arrangement = arrangementNow();
  const fits = PageLayout.allPanesFit(window.innerWidth, measures);
  const refitted = fits !== LayoutStore.fits.value;
  LayoutStore.fits.value = fits;
  if (
    arrangement !== LayoutStore.arrangement.value ||
    finePointer.matches !== LayoutStore.fine.value
  ) {
    if (LayoutStore.arrangement.value === "desk" && arrangement !== "desk")
      goOnInFocusedView();
    LayoutStore.arrangement.value = arrangement;
    LayoutStore.fine.value = finePointer.matches;
    DrawingStore.listSid.value = null;
    openFirstBesideList();
    redraw();
    tellHistory({ what: "arranged" });
  } else if (refitted && arrangement === "desk") redraw();
  else resizeColumns();
}

/* The sessions list that was a page of its own now has room for a session beside it. */
function openFirstBesideList(): void {
  if (
    LayoutStore.arrangement.value === "phone" ||
    SelectionStore.sid.value !== null
  )
    return;
  if (BoardStore.phase.value === "ready") chooseSession();
  else if (BoardStore.phase.value === "kept") chooseOnKeptBoard();
}

/* Where only one of the two views stays on screen, it is the one that has the focus, or the only
   one that was open, or else the one chosen last. */
function goOnInFocusedView(): void {
  const focused = document.activeElement;
  const before = SelectionStore.place.value;
  const place: Place = focused?.closest("#control")
    ? "control"
    : LayoutStore.shown.value.controlRail || focused?.closest("#app")
      ? overviewPlace(before)
      : before;
  const sid = SelectionStore.sid.value;
  /* A starting session has no Overview of its own to go on in. */
  if (!sid || place === before || currentSession()?.starting) return;
  goOnAt(sid, place);
}

/* Goes on at a place of the selected session, without a redraw. The kept board neither changes the
   address nor what is remembered. */
function goOnAt(sid: string, place: Place): void {
  SelectionStore.place.value = place;
  if (BoardStore.phase.value === "kept") return;
  rememberPlace(sid, place);
  tellHistory({ what: "corrected", address: { sid, place, item: null } });
}

/* The focus stays in what now covers the Control view. */
export function leaveControlView(): void {
  const focused = document.activeElement;
  if (focused instanceof HTMLElement && focused.closest("#control"))
    focused.blur();
}

/* Works out which parts surround the terminal, as PageLayout.controlParts() says, and whether the
   Control view is the compact one. It measures nothing. One view at a time and without a fine
   pointer the Control view of a live session is the compact one; one holding only a hint has the
   parts of the Overview. The compact view changes its parts for a keyboard that types into the
   session only, the panes of a touch screen for any, as it takes from the height of them all. */
export function chooseParts(): ControlParts {
  const fine = finePointer.matches;
  const live = controlLive();
  const { control, overview } = LayoutStore.shown.value;
  const arrangement = LayoutStore.arrangement.value;
  const view: View =
    control && !overview && (fine || live) ? "control" : "overview";
  const compact = arrangement === "phone" && !fine && view === "control";
  const panes = PageLayout.touchPanes({ arrangement, finePointer: fine });
  const terminalGivesWay = compact || panes;
  const use = LayoutStore.keyboardUse.value;
  const parts = PageLayout.controlParts({
    starting:
      (arrangement === "desk" || view === "control") &&
      currentSession()?.starting === true,
    finePointer: fine,
    arrangement,
    view,
    terminal: control && live,
    keyboardOpen: panes ? use !== null : compact && use === "session",
    low: LayoutStore.low.value,
    squeezed: LayoutStore.squeezed.value,
    messageFocused: LayoutStore.messageFocused.value,
    controlFocused: LayoutStore.controlFocused.value,
  });
  LayoutStore.parts.value = parts;
  const changed =
    compact !== LayoutStore.compact.value ||
    terminalGivesWay !== LayoutStore.terminalGivesWay.value;
  LayoutStore.compact.value = compact;
  LayoutStore.terminalGivesWay.value = terminalGivesWay;
  writeCompactView();
  if (changed) rescaleTerminalSoon();
  return parts;
}

/* ---------- the closed panes ---------- */

export function readClosedPanes(): void {
  Remembered.terminalClosed.value = PageLayout.readClosed(
    Remembered.storedValue(Remembered.TERMINAL_KEY),
  );
  Remembered.sessionsClosed.value = PageLayout.readClosed(
    Remembered.storedValue(Remembered.SESSIONS_PANE_KEY),
  );
}

/* Remembers that the user opened or closed a pane of the side-by-side layout, for every session and
   without a redraw. */
function rememberPane(pane: ClosingPane, open: boolean): void {
  const { control, controlRail } = LayoutStore.shown.value;
  const { terminalClosed, sessionsClosed } = PageLayout.paneChange({
    pane,
    open,
    fits: LayoutStore.fits.value,
    controlReachable: control || controlRail,
  });
  if (terminalClosed !== undefined) {
    Remembered.terminalClosed.value = terminalClosed;
    storeClosed(Remembered.TERMINAL_KEY, terminalClosed);
  }
  if (sessionsClosed !== undefined) {
    Remembered.sessionsClosed.value = sessionsClosed;
    storeClosed(Remembered.SESSIONS_PANE_KEY, sessionsClosed);
  }
}

function storeClosed(key: string, closed: boolean): void {
  Remembered.storeValue(key, closed ? "closed" : null);
}

export function closeControlView(closed: boolean): void {
  rememberPane("control", !closed);
  redrawPanes();
}

export function closeSessions(closed: boolean): void {
  rememberPane("sessions", !closed);
  redrawPanes();
}

/* A pane that changed to a rail or back fades in what it now holds. */
function redrawPanes(): void {
  const before = LayoutStore.shown.value;
  redraw();
  const after = LayoutStore.shown.value;
  if (after.sessionsRail !== before.sessionsRail) markArrival("sessions-pane");
  if (after.controlRail !== before.controlRail) markArrival("control-pane");
}

/* Has the next redraw show the Control view as a pane. One view at a time, no pane is closed and
   nothing changes. */
export function openControlPane(): void {
  if (LayoutStore.arrangement.value === "desk") rememberPane("control", true);
}

/* ---------- the handles between the columns ---------- */

/* Keeps a handle's rules together with the room they are for. */
function columnHandle<Room>(rules: HandleRules<Room>): ColumnHandle {
  function inRoom<Result>(ask: (room: Room) => Result): Result | null {
    const room = rules.room();
    return room && ask(room);
  }
  return {
    key: rules.key,
    stored: rules.stored,
    stands: rules.stands,
    shownWidth: rules.shownWidth,
    read: rules.read,
    text: (width) => inRoom((room) => rules.text(width, room)),
    clamp: (width) => inRoom((room) => rules.clamp(width, room)),
    storedWidth: (stored) => inRoom((room) => rules.storedWidth(stored, room)),
    keyAction: (event, width) =>
      inRoom((room) => rules.keyAction(event, width, room)),
    values: (width) => inRoom((room) => rules.values(width, room)),
  };
}

const SESSIONS_HANDLE = columnHandle({
  key: "agent-board.sessions",
  stored: Remembered.storedSessionsWidth,
  stands: () =>
    LayoutStore.arrangement.value === "desk" &&
    !LayoutStore.shown.value.sessionsRail,
  shownWidth: () => LayoutStore.sessionsWidth.value,
  room: () =>
    PageLayout.sessionsRoom(
      LayoutStore.measures.value,
      window.innerWidth,
      LayoutStore.shown.value.control,
    ),
  read: PageLayout.readSessionsWidth,
  text: PageLayout.sessionsText,
  clamp: PageLayout.sessionsWidth,
  storedWidth: PageLayout.sessionsWidth,
  keyAction: PageLayout.sessionsKey,
  values: PageLayout.sessionsValues,
});

const DIVIDER = columnHandle({
  key: "agent-board.split",
  stored: Remembered.storedSplit,
  stands: () => LayoutStore.sideBySide.value,
  shownWidth: () => LayoutStore.overviewWidth.value,
  room: () =>
    PageLayout.halves(
      LayoutStore.measures.value,
      window.innerWidth,
      LayoutStore.sessionsWidth.value,
    ),
  read: PageLayout.readSplit,
  text: PageLayout.splitText,
  clamp: PageLayout.clampOverview,
  storedWidth: PageLayout.overviewWidth,
  keyAction: PageLayout.dividerKey,
  values: (width, halves) =>
    PageLayout.separatorValues(width, halves, terminalColumns()),
});

export const HANDLES: Record<HandleId, ColumnHandle> = {
  "sessions-handle": SESSIONS_HANDLE,
  divider: DIVIDER,
};

/* What assistive technology is told of a handle; undefined for one that is not on screen. */
export function handleValues(id: HandleId): DividerValues | undefined {
  const width = HANDLES[id].shownWidth();
  return (width !== null && HANDLES[id].values(width)) || undefined;
}

/* The change of the width of `handle` that is going on. */
export function adjustmentOf(handle: ColumnHandle): Adjustment | null {
  const adjustment = LayoutStore.adjustment.value;
  return adjustment && adjustment.handle === handle ? adjustment : null;
}

/* ---------- the widths ---------- */

/* Gives the sessions list and the Overview half their widths, each null where no handle stands
   beside it. Says whether a width changed. */
export function sizeColumns(): boolean {
  if (!LayoutStore.measures.value) return false;
  const before = {
    sessions: LayoutStore.sessionsWidth.value,
    overview: LayoutStore.overviewWidth.value,
  };
  const sessions = widthBeside(SESSIONS_HANDLE);
  /* Before the Overview's, which shares with the Control view what the list leaves. */
  LayoutStore.sessionsWidth.value = sessions;
  const overview = widthBeside(DIVIDER);
  LayoutStore.overviewWidth.value = overview;
  if (sessions === before.sessions && overview === before.overview)
    return false;
  /* The lines in the lists wrap differently at another width. */
  keepPlace(() => writeColumnWidths(sessions, overview));
  return true;
}

/* The same outside a redraw, which itself has the terminal follow. */
export function resizeColumns(): void {
  if (sizeColumns()) rescaleTerminalSoon();
}

/* The width that the adjustment going on gives the part before `handle`, or else the stored one. */
function widthBeside(handle: ColumnHandle): number | null {
  if (!handle.stands()) return null;
  const adjustment = adjustmentOf(handle);
  return adjustment
    ? handle.clamp(adjustment.width)
    : handle.storedWidth(handle.stored.value);
}

export function readStoredWidth(handle: ColumnHandle): void {
  handle.stored.value = handle.read(Remembered.storedValue(handle.key));
}

export function readStoredWidths(): void {
  Object.values(HANDLES).forEach(readStoredWidth);
}

/* Follows another page that stored a value under `key`, or cleared the storage if that is null. */
export function followStoredWidth(key: string | null): void {
  for (const handle of Object.values(HANDLES)) {
    if (key !== handle.key && key !== null) continue;
    const adjustment = adjustmentOf(handle);
    if (adjustment) {
      adjustment.storedMeanwhile = true;
      continue;
    }
    readStoredWidth(handle);
    resizeColumns();
  }
}
