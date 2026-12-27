/* What of the Decisions view is on screen, and where: it is kept through every change of heights. */

import { outlineOf } from "./decisions-lists.ts";
import type { ListsSnapshot } from "./decisions-lists.ts";
import { rowElement } from "./components/tracked-row.ts";
import { barStands, drawnAs } from "./frame.ts";
import { barBottom, mainScroll } from "./page.tsx";
import { openRowsOf, stepsBetween } from "./rules/list-outline.ts";
import * as ListUpdate from "./rules/list-update.ts";
import type { Area, PlacedRow } from "./rules/list-update.ts";
import * as DrawingStore from "./stores/drawing.ts";
import * as SelectionStore from "./stores/selection.ts";
import * as TapStore from "./stores/tap.ts";

/* What a change is made up for by: the rows in sight, the header of the fold that the user pressed,
   or nothing. */
export type Keep = boolean | Element;

/* Found again by its id, as a draw may give it another element. */
type Header = { id: string; top: number };

/* `rows` are those in sight, from top to bottom; with a header only the first of them, for when the
   header is gone after the change. */
type Seen = {
  rows: PlacedRow[];
  area: Area;
  scroll: number;
  header: Header | null;
};

/* What the page showed before a change. */
type Place = {
  lists: ListsSnapshot | null;
  /** What was in sight; null where the change is not made up for. */
  seen: Seen | null;
  /** The change was a redraw, so another session or other lists may be on screen. */
  redrawn: boolean;
};

type OpenRow = { key: string; element: HTMLElement };

type Moved = { before: number; after: number };

let keeping: Place | null = null;

/* Runs `change`, which may change the height of anything on the page and has drawn it when it
   returns, and keeps what is on screen where it was. Browsers with scroll anchoring mostly do so
   themselves; the correction makes up for what is left, which is all of it in a browser without.
   Within another call it only runs, and the outer call corrects once for everything.

   With `header`, what folds or unfolds what stands below it, it is that header that stays, whatever
   is in sight above or below. Only where the page gets too short to be scrolled so far does it move,
   by what is missing. */
export function keepPlace(change: () => void, header?: Element): void {
  settleAfter(change, header ?? true);
}

/* Runs `change` as keepPlace() does, or leaves the page as the change moves it. */
export function settleAfter(change: () => void, keep: Keep): void {
  if (keeping) {
    change();
    return;
  }
  const place: Place = {
    lists: DrawingStore.lists.value,
    seen: keep ? whatIsSeen(keep === true ? null : keep) : null,
    redrawn: false,
  };
  keeping = place;
  try {
    change();
  } finally {
    keeping = null;
  }
  settlePlace(place);
}

/* Says that the change under way is a redraw. */
export function noteRedraw(): void {
  if (keeping) keeping.redrawn = true;
}

/* What scrolls a column of the workspace, as the page now stands: on a wide desk the column itself,
   the document otherwise. */
export function scrollerOf(column: Element): Element {
  return drawnAs("desk") ? column : (document.scrollingElement ?? column);
}

function decisionsScroller(): Element {
  return scrollerOf(mainScroll());
}

/* The part of the window the lists are seen in: that of what scrolls them, below the bar where that
   sticks to its top. */
export function areaSeen(): Area {
  const column = mainScroll();
  if (decisionsScroller() === column) {
    const { top, bottom } = column.getBoundingClientRect();
    return { top, bottom };
  }
  return {
    top: barStands() ? barBottom() : 0,
    bottom: document.documentElement.clientHeight,
  };
}

function whatIsSeen(header: Element | null): Seen {
  const area = areaSeen();
  return {
    rows: ListUpdate.rowsInArea(
      openRows(),
      placed,
      area,
      header ? 1 : Infinity,
    ),
    area,
    scroll: decisionsScroller().scrollTop,
    header: header && {
      id: header.id,
      top: header.getBoundingClientRect().top,
    },
  };
}

/* The rows that are on the page to be seen, neither folded away nor in a closed group, from top to
   bottom. It follows from the lists that are drawn, so nothing is measured. */
export function openRows(): OpenRow[] {
  const lists = DrawingStore.lists.value;
  if (!lists) return [];
  return openRowsOf(outlineOf(lists)).flatMap(({ key }) => {
    const element = rowElement(key);
    return element ? [{ key, element }] : [];
  });
}

function placed({ key, element }: OpenRow): PlacedRow {
  const { top, bottom } = element.getBoundingClientRect();
  return { key, top, bottom };
}

/* Brings what was in sight before a change back to where it was, and takes the reader to where a
   redraw is to show them. */
function settlePlace({ lists, seen, redrawn }: Place): void {
  const now = DrawingStore.lists.value;
  if (seen && lists) {
    if (!now) leave(lists.sid, seen);
    else if (now.shownAs === lists.shownAs) correct(seen, lists, now);
  }
  if (!redrawn) return;
  startAtTop(lists, now);
  if (now) land(now.sid);
}

/* Where the top of a pressed header was and is now; null where there is none, or it is gone. */
function headerMoved({ header }: Seen): Moved | null {
  const element = header && document.getElementById(header.id);
  return element
    ? { before: header.top, after: element.getBoundingClientRect().top }
    : null;
}

/* The same for the row that was being looked at. */
function rowMoved(
  { rows, area }: Seen,
  before: ListsSnapshot,
  now: ListsSnapshot,
): Moved | null {
  const after = new Map(openRows().map((row) => [row.key, row]));
  const still = rows.filter((row) => after.has(row.key));
  const key = ListUpdate.lookedAt(
    still,
    area,
    stepsBetween(outlineOf(before), outlineOf(now)),
  );
  const lookedAt = still.find((row) => row.key === key);
  const row = lookedAt && after.get(lookedAt.key);
  return row ? { before: lookedAt.top, after: placed(row).top } : null;
}

function correct(seen: Seen, before: ListsSnapshot, now: ListsSnapshot): void {
  const moved = headerMoved(seen) ?? rowMoved(seen, before, now);
  if (!moved) return;
  const { scroll } = seen;
  const last = DrawingStore.placeRest.value;
  const correction = ListUpdate.correction({
    ...moved,
    scroll,
    rest:
      last.shownAs === now.shownAs && last.scroll === scroll
        ? last.distance
        : 0,
  });
  let { rest } = correction;
  const scroller = decisionsScroller();
  if (correction.distance) {
    const from = scroller.scrollTop;
    scroller.scrollBy({ top: correction.distance, behavior: "instant" });
    rest = ListUpdate.restAfter(correction.distance, scroller.scrollTop - from);
  }
  DrawingStore.placeRest.value = {
    distance: rest,
    scroll: scroller.scrollTop,
    shownAs: now.shownAs,
  };
}

/* Remembers what was looked at in lists that are off the page now, for goBack(). */
function leave(sid: string, { rows, area, scroll }: Seen): void {
  const key = scroll > 0 ? ListUpdate.lookedAt(rows, area, []) : null;
  const row = rows.find((shown) => shown.key === key);
  DrawingStore.placeLeft.value = row
    ? { sid, key: row.key, offset: row.top - area.top }
    : null;
}

/* Scrolls lists that are on the page again to where they were left; says whether it could. */
function goBack(): boolean {
  const left = DrawingStore.placeLeft.value;
  DrawingStore.placeLeft.value = null;
  if (!left || left.sid !== SelectionStore.sid.value) return false;
  const row = openRows().find((shown) => shown.key === left.key);
  if (!row) return false;
  decisionsScroller().scrollBy({
    top: placed(row).top - areaSeen().top - left.offset,
    behavior: "instant",
  });
  return true;
}

/* The Decisions view starts at its top when another session comes on screen, and lists that are
   shown again after they were not go back to where they were. */
function startAtTop(
  before: ListsSnapshot | null,
  now: ListsSnapshot | null,
): void {
  const arrived = DrawingStore.drawnSid.value !== SelectionStore.sid.value;
  const shownAgain = !!now && now.shownAs !== before?.shownAs;
  DrawingStore.drawnSid.value = SelectionStore.sid.value;
  if (arrived) DrawingStore.placeLeft.value = null;
  if (arrived || (shownAgain && !goBack()))
    decisionsScroller().scrollTo({ top: 0, behavior: "instant" });
}

/* Takes the reader to what a tapped notification was about. The row's own scroll margin keeps it
   clear of what stands at the top. */
function land(sid: string): void {
  const landing = TapStore.landing.value;
  if (landing?.sid !== sid) return;
  const row = openRows().find(({ key }) => key === landing.key);
  if (row) row.element.scrollIntoView({ block: "start", behavior: "instant" });
  else decisionsScroller().scrollTo({ top: 0, behavior: "instant" });
}
