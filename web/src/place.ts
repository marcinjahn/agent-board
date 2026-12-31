/* What of the Overview is on screen, and where: it is kept through every change of heights. */

import { rowElement } from "./components/tracked-row.ts";
import { drawnAs, writeFootHeight, writtenFootHeight } from "./frame.ts";
import { atRest } from "./movement.ts";
import { outlineOf } from "./overview-lists.ts";
import type { ListsSnapshot } from "./overview-lists.ts";
import {
  mainScroll,
  overviewFootHeight,
  overviewFootRoom,
  pagePane,
  placesBarRoom,
} from "./page.tsx";
import { DEPLOYS } from "./rules/fragment.ts";
import { openRowsOf, stepsBetween } from "./rules/list-outline.ts";
import * as ListUpdate from "./rules/list-update.ts";
import type { Area, PlacedRow } from "./rules/list-update.ts";
import type { OverviewPlace } from "./rules/places.ts";
import * as DeploysStore from "./stores/deploys.ts";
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
  atRest(() => {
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
  });
}

/* Says that the change under way is a redraw. */
export function noteRedraw(): void {
  if (keeping) keeping.redrawn = true;
}

/* What scrolls a column of the workspace, as the page now stands: side by side the column itself, on
   a phone the pane below the bar. */
export function scrollerOf(column: Element): Element {
  return drawnAs("desk") ? column : pagePane();
}

function overviewScroller(): Element {
  return scrollerOf(mainScroll());
}

/* What stands over the lower end of what scrolls the lists: the row of the places on a phone, the
   message box opened there, which may be higher, or the foot of the Inbox. The room below the
   lists, --covered-below of the style sheet, does not follow the opened box. */
export function lowerEdgeRoom(): number {
  return Math.max(placesBarRoom(), overviewFootRoom());
}

/* Has the end of the lists keep clear of the foot of the Overview. To be called when that may have
   another height, before anything is scrolled. A page scrolled to its end would move with the room
   taken from it, so there the room is given back only as far as nothing in sight moves. */
export function measureFoot(): void {
  const { scrollTop, scrollHeight, clientHeight } = overviewScroller();
  const kept =
    scrollTop > 0
      ? writtenFootHeight() - (scrollHeight - clientHeight - scrollTop)
      : 0;
  writeFootHeight(Math.max(overviewFootHeight(), kept));
}

/* Gives back what measureFoot() had to keep, as far as the page was scrolled away from its end. */
export function giveBackFootRoom(): void {
  if (writtenFootHeight() > overviewFootHeight()) measureFoot();
}

/* The part of the window the lists are seen in: the box of what scrolls them, down to what stands
   over its lower end. */
export function areaSeen(): Area {
  const { top, bottom } = overviewScroller().getBoundingClientRect();
  return { top, bottom: bottom - lowerEdgeRoom() };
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
    scroll: overviewScroller().scrollTop,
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
    if (now?.shownAs === lists.shownAs) correct(seen, lists, now);
    else leave(lists.place, seen);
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
  const scroller = overviewScroller();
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

/* Remembers what was looked at in a place that is off the page now, for goBack(). */
function leave(place: OverviewPlace, { rows, area, scroll }: Seen): void {
  const key = scroll > 0 ? ListUpdate.lookedAt(rows, area, []) : null;
  const row = rows.find((shown) => shown.key === key);
  DrawingStore.placeLeft.value = {
    ...DrawingStore.placeLeft.value,
    [place]: row ? { key: row.key, offset: row.top - area.top } : null,
  };
}

/* Scrolls a place that is on the page again to where it was left; says whether it could. */
function goBack(place: OverviewPlace): boolean {
  const left = DrawingStore.placeLeft.value[place];
  if (!left) return false;
  const row = openRows().find((shown) => shown.key === left.key);
  if (!row) return false;
  overviewScroller().scrollBy({
    top: placed(row).top - areaSeen().top - left.offset,
    behavior: "instant",
  });
  return true;
}

/* The Overview starts at its top when another session or the deploys come on screen, and a place that
   is shown again after it was not goes back to where it was. */
function startAtTop(
  before: ListsSnapshot | null,
  now: ListsSnapshot | null,
): void {
  const onScreen = DeploysStore.chosen.value
    ? DEPLOYS
    : SelectionStore.sid.value;
  const arrived = DrawingStore.drawnSid.value !== onScreen;
  const shownAgain = !!now && now.shownAs !== before?.shownAs;
  DrawingStore.drawnSid.value = onScreen;
  if (arrived) DrawingStore.placeLeft.value = {};
  if (arrived || (shownAgain && !goBack(now.place)))
    overviewScroller().scrollTo({ top: 0, behavior: "instant" });
}

/* Takes the reader to what a tapped notification was about. The row's own scroll margin keeps it
   clear of what stands at the top. */
function land(sid: string): void {
  const landing = TapStore.landing.value;
  if (landing?.sid !== sid) return;
  const row = openRows().find(({ key }) => key === landing.key);
  if (row) row.element.scrollIntoView({ block: "start", behavior: "instant" });
  else overviewScroller().scrollTo({ top: 0, behavior: "instant" });
}
