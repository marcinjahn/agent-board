/* Opens a row of the Overview by itself, in a sheet over its pane, and closes it. One at a time. */

import { focusOpenedRow, isInOpenedRow } from "./components/opened-row.tsx";
import { focusRow } from "./components/tracked-row.ts";
import { barStands } from "./frame.ts";
import { isStored, withOpened } from "./overview-lists.ts";
import type { ListsSnapshot, OpenedEntry } from "./overview-lists.ts";
import { tellHistory } from "./page-history.ts";
import { changeOverview, focusBackButton, focusSessionList } from "./page.tsx";
import { openRows } from "./place.ts";
import { turnReport } from "./report-bodies.ts";
import { isOpen } from "./rules/notification-rules.ts";
import { rowsAround } from "./rules/session-follow.ts";
import { currentSession, listInSight } from "./sessions.ts";
import { placeSheet } from "./sheet-place.ts";
import { followOpenedStep } from "./step-work.ts";
import * as DrawingStore from "./stores/drawing.ts";
import * as OpenedStore from "./stores/opened.ts";
import type { Opened, OpenedRow } from "./stores/opened.ts";
import * as SelectionStore from "./stores/selection.ts";

type Opening = {
  /** What the user pressed on the page, a key included, gets an entry in the history. It must then
      be called within the handler of that press. */
  by: "press" | "notice";
  /** The id of the element in the sheet that is to have the focus. */
  focus?: string;
  /** The row as it was open before. An item that the board has no more opens as it was there, if
      something is typed in its field. */
  last?: OpenedEntry | null;
};

/* The keys of the rows in sight when the row was opened. */
let rowsBefore: string[] = [];

/* Says whether the lists on screen have the row; without it nothing changes. */
export function openRow(row: OpenedRow, { by, focus, last }: Opening): boolean {
  const session = currentSession();
  const drawn = DrawingStore.lists.value;
  if (session?.id !== row.sid || drawn?.sid !== row.sid) return false;
  const lists = withOpened(drawn, session, row, last);
  if (!lists.opened) return false;

  const before = OpenedStore.opened.value;
  if (!before) {
    rowsBefore = openRows().map(({ key }) => key);
    if (by === "press") tellHistory({ what: "opened", over: "opened" });
  }
  OpenedStore.opened.value = {
    ...row,
    hasEntry: before ? before.hasEntry : by === "press",
  };
  placeSheet();
  show(lists);
  focusOpenedRow(focus);
  fetchText(session.id, lists.opened);
  return true;
}

/* The board leaves out the text of a report that was read. */
function fetchText(sid: string, opened: OpenedEntry): void {
  if (opened.kind !== "item" || !isStored(opened.entry)) return;
  const { item } = opened.entry;
  if (item.kind === "report" && !isOpen(item))
    turnReport({ sid, id: item.id }, true);
}

export function closeOpenedRow(): void {
  const closed = OpenedStore.opened.value;
  if (!closed) return;
  OpenedStore.opened.value = null;
  const lists = DrawingStore.lists.value;
  if (lists) show({ ...lists, opened: null });
  settleClosed(closed);
}

/* Closes the open row with what `draw` draws, so that both are on screen at once. */
export function closeOpenedRowWith(draw: () => void): void {
  const closed = OpenedStore.opened.value;
  OpenedStore.opened.value = null;
  draw();
  if (closed) settleClosed(closed);
}

/* One step out of the sheet, for Escape and for a browser that asks to close it without a key: out
   of a field with something typed in it first. */
export function leaveOpenedRow(): void {
  if (isTypedInSheet(document.activeElement)) focusOpenedRow();
  else closeOpenedRow();
}

/* To be called with the lists that are about to be drawn: an open row that they have no more is open
   no more. What it returns is to be called once they are drawn. */
export function closeLostRow(lists: ListsSnapshot | null): () => void {
  const lost = OpenedStore.opened.value;
  if (!lost || lists?.opened) return () => {};
  OpenedStore.opened.value = null;
  return () => settleClosed(lost);
}

function show(lists: ListsSnapshot): void {
  followOpenedStep(lists);
  DrawingStore.lists.value = lists;
  changeOverview({ lists });
}

function settleClosed({ sid, key, hasEntry }: Opened): void {
  if (hasEntry) tellHistory({ what: "closed", over: "opened" });
  const now = DrawingStore.lists.value;
  const standing = openRows().map((row) => row.key);
  const rows =
    now?.sid === sid ? [...rowsAround(key, rowsBefore), ...standing] : standing;
  rowsBefore = [];
  if (rows.some((row) => standing.includes(row) && focusRow(row))) return;
  if (barStands() && !listInSight()) focusBackButton({ preventScroll: true });
  else focusSessionList(SelectionStore.sid.value);
}

function isTypedInSheet(element: Element | null): boolean {
  const isField =
    element instanceof HTMLTextAreaElement ||
    (element instanceof HTMLInputElement && element.type === "text");
  return isField && isInOpenedRow(element) && element.value !== "";
}
