/* Works out from the page's own measures how the window is arranged and how wide its columns
   are. */

import { cssValue } from "./css-values.ts";
import { writeColumnWidths } from "./frame.ts";
import { pageScript } from "./page-script.ts";
import * as PageLayout from "./rules/page-layout.ts";
import type { DividerValues, View } from "./rules/page-layout.ts";
import * as DrawingStore from "./stores/drawing.ts";
import * as LayoutStore from "./stores/layout.ts";
import type { Adjustment, ColumnHandle, HandleId, HandleRules } from "./stores/layout.ts";
import * as Remembered from "./stores/remembered.ts";
import * as SelectionStore from "./stores/selection.ts";

export const finePointer = matchMedia("(pointer: fine)");

/* ---------- the arrangement ---------- */

/* Draws the page again when the arrangement changes. */
export function updateLayout(): void {
  const terminal = pageScript().sizeTerminalFont();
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
    if ((LayoutStore.sideBySide.value || LayoutStore.shown.value.rail) && arrangement !== "desk")
      goOnInFocusedView();
    LayoutStore.arrangement.value = arrangement;
    LayoutStore.fine.value = finePointer.matches;
    DrawingStore.listSid.value = null;
    pageScript().redraw();
  } else {
    resizeColumns();
    pageScript().placeStartForm();
  }
}

/* Where only one of the two views stays on screen, it is the one that has the focus, or the only
   one that was open. */
function goOnInFocusedView(): void {
  const focused = document.activeElement;
  const view: View = focused?.closest("#control")
    ? "control"
    : LayoutStore.shown.value.rail || focused?.closest("#app")
      ? "decisions"
      : SelectionStore.view.value;
  if (!SelectionStore.sid.value || view === SelectionStore.view.value) return;
  pageScript().goOnIn(view);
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
    keyAction: (event, width) => inRoom((room) => rules.keyAction(event, width, room)),
    values: (width) => inRoom((room) => rules.values(width, room)),
  };
}

const SESSIONS_HANDLE = columnHandle({
  key: "agent-board.sessions",
  stored: Remembered.storedSessionsWidth,
  stands: () => LayoutStore.arrangement.value !== "phone",
  shownWidth: () => LayoutStore.sessionsWidth.value,
  room: () => PageLayout.sessionsRoom(LayoutStore.measures.value, window.innerWidth),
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
  shownWidth: () => LayoutStore.decisionsWidth.value,
  room: () => PageLayout.halves(LayoutStore.measures.value, window.innerWidth),
  read: PageLayout.readSplit,
  text: PageLayout.splitText,
  clamp: PageLayout.clampDecisions,
  storedWidth: PageLayout.decisionsWidth,
  keyAction: PageLayout.dividerKey,
  values: (width, halves) =>
    PageLayout.separatorValues(width, halves, pageScript().terminalColumns()),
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

/* Gives the sessions list and the Decisions half their widths. The list comes first: the halves
   share what it leaves. Beside the rail the first column of the Decisions view keeps the width it
   has beside the terminal, so closing and opening wraps none of its lines anew. Says whether a
   width changed. */
export function sizeColumns(): boolean {
  if (!LayoutStore.measures.value) return false;
  const list = handleWidth(SESSIONS_HANDLE);
  if (list === null) return false;
  LayoutStore.measures.value = { ...LayoutStore.measures.value, sessions: list };
  const sessions = SESSIONS_HANDLE.stands() ? list : null;
  const decisions =
    DIVIDER.stands() || LayoutStore.shown.value.rail ? handleWidth(DIVIDER) : null;
  if (
    sessions === LayoutStore.sessionsWidth.value &&
    decisions === LayoutStore.decisionsWidth.value
  )
    return false;
  LayoutStore.sessionsWidth.value = sessions;
  LayoutStore.decisionsWidth.value = decisions;
  /* The lines in the lists wrap differently at another width. */
  pageScript().keepPlace(() => writeColumnWidths(sessions, decisions));
  return true;
}

/* The same outside a redraw, which itself has the terminal follow. */
export function resizeColumns(): void {
  if (sizeColumns()) pageScript().rescaleTerminalSoon();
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
