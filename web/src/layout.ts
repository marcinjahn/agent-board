/* Works out from the page's own measures how the window is arranged and how wide its columns
   are. */

import { rescaleTerminalSoon } from "./control-view.ts";
import { cssValue } from "./css-values.ts";
import { barStands, writeColumnWidths, writeCompactView } from "./frame.ts";
import { tellHistory } from "./page-history.ts";
import { keepPlace } from "./place.ts";
import { redraw } from "./redraw.ts";
import * as PageLayout from "./rules/page-layout.ts";
import type { ControlParts, DividerValues, View } from "./rules/page-layout.ts";
import { overviewPlace } from "./rules/places.ts";
import type { Place } from "./rules/places.ts";
import { chooseSession, rememberPlace } from "./selected-session.ts";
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

/* Draws the page again when the arrangement changes. */
export function updateLayout(): void {
  const terminal = sizeTerminalFont();
  /* What the columns take of the window on a wide desk, where the document does not scroll. */
  const desk = {
    padLeft: 0,
    padRight: 0,
    scrollbar: 0,
    handle: parseFloat(cssValue("--handle")),
    gap: parseFloat(cssValue("--handle")),
    column: parseFloat(cssValue("--main-width")),
    frameSides: terminal.frameSides,
    cellWidth: terminal.cellWidth,
  };
  LayoutStore.needed.value = PageLayout.sideBySideWidth(desk);
  const arrangement = PageLayout.arrangement({
    windowWidth: window.innerWidth,
    needed: LayoutStore.needed.value,
    finePointer: finePointer.matches,
  });
  LayoutStore.measures.value =
    arrangement === "desk" ? desk : { ...desk, scrollbar: scrollbarWidth() };
  if (
    arrangement !== LayoutStore.arrangement.value ||
    finePointer.matches !== LayoutStore.fine.value
  ) {
    if (
      (LayoutStore.sideBySide.value || LayoutStore.shown.value.rail) &&
      arrangement !== "desk"
    )
      goOnInFocusedView();
    LayoutStore.arrangement.value = arrangement;
    LayoutStore.fine.value = finePointer.matches;
    DrawingStore.listSid.value = null;
    openFirstBesideList();
    redraw();
    tellHistory({ what: "arranged" });
  } else resizeColumns();
}

/* The sessions list that was a page of its own now has room for a session beside it. */
function openFirstBesideList(): void {
  if (
    LayoutStore.arrangement.value !== "phone" &&
    SelectionStore.sid.value === null &&
    BoardStore.phase.value === "ready"
  )
    chooseSession();
}

/* Where only one of the two views stays on screen, it is the one that has the focus, or the only
   one that was open. */
function goOnInFocusedView(): void {
  const focused = document.activeElement;
  const before = SelectionStore.place.value;
  const place: Place = focused?.closest("#control")
    ? "control"
    : LayoutStore.shown.value.rail || focused?.closest("#app")
      ? overviewPlace(before)
      : before;
  const sid = SelectionStore.sid.value;
  if (!sid || place === before) return;
  goOnAt(sid, place);
}

/* Goes on at a place of the selected session, without a redraw. */
function goOnAt(sid: string, place: Place): void {
  rememberPlace(sid, place);
  tellHistory({ what: "corrected", address: { sid, place, item: null } });
  SelectionStore.place.value = place;
}

/* The focus stays in what now covers the Control view. */
export function leaveControlView(): void {
  const focused = document.activeElement;
  if (focused instanceof HTMLElement && focused.closest("#control"))
    focused.blur();
}

/* Works out which parts surround the terminal, as PageLayout.controlParts() says, and whether the
   Control view is the compact one. It measures nothing. Without a fine pointer the Control view of a
   live session is the compact one; a Control view holding only a hint has the parts of the
   Overview. */
export function chooseParts(): ControlParts {
  const fine = finePointer.matches;
  const live = controlLive();
  const { control, overview } = LayoutStore.shown.value;
  const view: View =
    control && !overview && (fine || live) ? "control" : "overview";
  const compact = !fine && view === "control";
  const parts = PageLayout.controlParts({
    starting: view === "control" && currentSession()?.starting === true,
    finePointer: fine,
    wide: LayoutStore.arrangement.value === "desk",
    phone: barStands(),
    view,
    terminal: control && live,
    keyboardOpen: compact && LayoutStore.keyboardUse.value === "session",
    low: LayoutStore.low.value,
    squeezed: LayoutStore.squeezed.value,
    messageFocused: LayoutStore.messageFocused.value,
  });
  LayoutStore.parts.value = parts;
  const changed = compact !== LayoutStore.compact.value;
  LayoutStore.compact.value = compact;
  writeCompactView();
  if (changed) rescaleTerminalSoon();
  return parts;
}

/* The width of a classic scrollbar, 0 where scrollbars overlay the page. */
function scrollbarWidth(): number {
  const probe = document.createElement("div");
  probe.style.cssText =
    "position: absolute; top: -100px; width: 100px; height: 50px; overflow: scroll";
  document.body.append(probe);
  const width = probe.offsetWidth - probe.clientWidth;
  probe.remove();
  return width;
}

/* ---------- the closed Control view ---------- */

export function readTerminalClosed(): void {
  Remembered.terminalClosed.value = PageLayout.readTerminalClosed(
    Remembered.storedValue(Remembered.TERMINAL_KEY),
  );
}

/* Closes or opens the Control view of the side-by-side layout, for every session. */
export function closeControlView(closed: boolean): void {
  Remembered.terminalClosed.value = closed;
  Remembered.storeValue(Remembered.TERMINAL_KEY, closed ? "closed" : null);
  redraw();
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
  stands: () => LayoutStore.arrangement.value !== "phone",
  shownWidth: () => LayoutStore.sessionsWidth.value,
  room: () =>
    PageLayout.sessionsRoom(LayoutStore.measures.value, window.innerWidth),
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
  room: () => PageLayout.halves(LayoutStore.measures.value, window.innerWidth),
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

/* Gives the sessions list and the Overview half their widths. The list comes first: the halves
   share what it leaves. Beside the rail the first column of the Overview keeps the width it
   has beside the terminal, so closing and opening wraps none of its lines anew. Says whether a
   width changed. */
export function sizeColumns(): boolean {
  if (!LayoutStore.measures.value) return false;
  const list = handleWidth(SESSIONS_HANDLE);
  if (list === null) return false;
  LayoutStore.measures.value = {
    ...LayoutStore.measures.value,
    sessions: list,
  };
  const sessions = SESSIONS_HANDLE.stands() ? list : null;
  const overview =
    DIVIDER.stands() || LayoutStore.shown.value.rail
      ? handleWidth(DIVIDER)
      : null;
  if (
    sessions === LayoutStore.sessionsWidth.value &&
    overview === LayoutStore.overviewWidth.value
  )
    return false;
  LayoutStore.sessionsWidth.value = sessions;
  LayoutStore.overviewWidth.value = overview;
  /* The lines in the lists wrap differently at another width. */
  keepPlace(() => writeColumnWidths(sessions, overview));
  return true;
}

/* The same outside a redraw, which itself has the terminal follow. */
export function resizeColumns(): void {
  if (sizeColumns()) rescaleTerminalSoon();
}

/* The width that the adjustment going on gives the part before `handle`, or else the stored one. */
function handleWidth(handle: ColumnHandle): number | null {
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
