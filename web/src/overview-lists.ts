/* What the Overview is to have below the header of the session, read from the stores once per
   redraw. Its place for the items has the open ones, the notice of the session's start, the reports
   to the user, the custom views, then what is finished. The initiative is a place of its own. */

import { agentControlOf, keyOf, rowKeyOf } from "./item-place.ts";
import type { ItemRef } from "./item-place.ts";
import type { Item } from "./payloads.ts";
import * as ItemRules from "./rules/item-rules.ts";
import type { CopyControl, Delivery } from "./rules/item-rules.ts";
import type { Outline } from "./rules/list-outline.ts";
import * as ListUpdate from "./rules/list-update.ts";
import * as MirroredItems from "./rules/mirrored-items.ts";
import type { ListedItem } from "./rules/mirrored-items.ts";
import * as NotificationRules from "./rules/notification-rules.ts";
import { overviewPlace } from "./rules/places.ts";
import type { OverviewPlace } from "./rules/places.ts";
import { searchField } from "./rules/search-field.ts";
import type { SearchField } from "./rules/search-field.ts";
import * as SessionFollow from "./rules/session-follow.ts";
import { takeOver, takeOverList } from "./rules/unchanged.ts";
import { found, matches } from "./search.ts";
import { initiativeView, itemViewsOf } from "./session-places.ts";
import {
  controlState,
  isEnded,
  itemsShown,
  reportsToRead,
} from "./sessions.ts";
import type { ListedSession } from "./sessions.ts";
import * as OpenedStore from "./stores/opened.ts";
import type { OpenedRow } from "./stores/opened.ts";
import * as RowStore from "./stores/rows.ts";
import * as SelectionStore from "./stores/selection.ts";
import { canBeSearched, framedView, viewKey } from "./view-frames.ts";
import * as Views from "./views.ts";
import type {
  HeadRow,
  Progress,
  ShownNote,
  ViewModule,
  ViewRow,
} from "./views.ts";

export type StoredEntry = {
  key: string;
  mark: string;
  number: number | string;
  item: Item;
  /** What is said of the user's answer; null where the row has the answer controls or nothing to
      say. */
  delivery: Delivery | null;
  /** The user has opened the answer field. */
  editing: boolean;
  /** The row offers to close the item beside what became of the answer. */
  close: boolean;
  agent: CopyControl;
};

/* A dialog open in the session's terminal, or one that just ended. */
export type MirroredEntry = {
  key: string;
  mark: string;
  number: string;
  mirrored: ListedItem;
  /** The row has the button to the Control view. */
  openable: boolean;
};

export type ItemEntry = StoredEntry | MirroredEntry;

export type GroupKey =
  "queue" | "prs" | "prs-finished" | "waiting" | "reports" | "done";

export type ItemGroup = {
  key: GroupKey;
  /** What the heading shows. */
  count: number;
  /** Of a group that can be closed. */
  open: boolean;
  rows: ItemEntry[];
};

export type ViewEntry = {
  key: string;
  mark: string;
  row: ViewRow;
  /** The item that the row is of, if any. */
  item: Item | null;
};

export type FrameHead = {
  mark: string;
  title: string;
  /** What the section is called in place of its title, which then stands in the summary. */
  kind: string | null;
  count: number | string | null;
  progress: Progress | null;
  notes: ShownNote[];
  open: boolean;
};

export type CustomView = {
  key: string;
  view: ViewModule;
  head: FrameHead;
  /** The key of the fold of the whole view. */
  headKey: string;
  /** The sentence where there is nothing to show. */
  empty: string | null;
  rows: ViewEntry[];
  /** Those that a row may draw. */
  items: Item[];
};

export type ItemsFrame = {
  head: FrameHead;
  empty: string | null;
  /** What waits, for the user or for others. */
  groups: ItemGroup[];
};

/* The reports that the user has not read. */
export type ReportsFrame = { head: FrameHead; group: ItemGroup };

/* What the server says of the start of the session, until the user dismisses it. */
export type WindowNotice = { key: string; mark: string; text: string };

/* The row that is open by itself. */
export type OpenedEntry =
  | { kind: "item"; key: string; entry: ItemEntry }
  | { kind: "step"; key: string; entry: ViewEntry };

export type ListsSnapshot = {
  sid: string;
  /** The one whose content is on screen; the other's is there out of sight. */
  place: OverviewPlace;
  /** Another number each time the lists of a place come on screen. */
  shownAs: number;
  /** Null where the session has none. */
  initiative: CustomView | null;
  items: ItemsFrame;
  windowNotice: WindowNotice | null;
  /** Null where there is none to read. */
  reports: ReportsFrame | null;
  /** Those that stand among the items. */
  views: CustomView[];
  /** The groups of what is finished, which stand by themselves. */
  finished: ItemGroup[];
  search: SearchField;
  query: string;
  /** Archiving the session asks to be confirmed. */
  confirmArchive: boolean;
  /** Null where none is open, or the page has no such row in this place any more. */
  opened: OpenedEntry | null;
};

/* The key of the reports' frame. */
export const REPORTS = "reports";

let timesShown = 0;

/* `shown` are the lists on screen, if any, and `hidden` those that the page keeps out of sight. What
   says the same as there is taken over from them. */
export function readLists(
  session: ListedSession,
  shown: ListsSnapshot | null,
  hidden: ListsSnapshot | null = null,
): ListsSnapshot {
  const place = overviewPlace(SelectionStore.place.value);
  const same = shown?.sid === session.id ? shown : null;
  const before = same ?? (hidden?.sid === session.id ? hidden : null);
  const view = initiativeView(session);
  /* Its rows are of no items, so a change of one is no change of it. */
  const initiative = view && readView(session, view, []);
  const next = {
    sid: session.id,
    place,
    shownAs: same?.place === place ? same.shownAs : ++timesShown,
    initiative,
    ...readItems(session),
    windowNotice: readWindowNotice(session),
    views: itemViewsOf(session).flatMap(
      (view) => readView(session, view, itemsShown(session.id)) ?? [],
    ),
    search: readSearch(session),
    query: SelectionStore.query.value,
    confirmArchive: SelectionStore.confirmArchive.value === session.id,
    opened: readOpened(session, place, initiative, OpenedStore.opened.value),
  };
  return before ? withUnchanged(before, next) : next;
}

/* `lists` with `row` as the open one, and all else as it is. */
export function withOpened(
  lists: ListsSnapshot,
  session: ListedSession,
  row: OpenedRow | null,
): ListsSnapshot {
  const opened = readOpened(session, lists.place, lists.initiative, row);
  return { ...lists, opened: unchangedOpened(lists.opened, opened) };
}

/* A search that does not find the row leaves it open. */
function readOpened(
  session: ListedSession,
  place: OverviewPlace,
  initiative: CustomView | null,
  row: OpenedRow | null,
): OpenedEntry | null {
  if (row?.sid !== session.id) return null;
  const { kind, key } = row;
  if (kind === "step") {
    const entry =
      place === "initiative" && initiative?.rows.find((row) => row.key === key);
    return entry ? { kind, key, entry } : null;
  }
  if (place !== "items") return null;
  const hasKey = ({ id }: { id: string }) =>
    SessionFollow.itemKey(session.id, id) === key;
  const item = itemsShown(session.id).find(hasKey);
  if (item) return { kind, key, entry: readEntry(session, item, "") };
  const entry = mirroredEntries(session, hasKey)[0]?.entry;
  return entry ? { kind, key, entry } : null;
}

/* ---------- what stays the same ---------- */

function withUnchanged(
  before: ListsSnapshot,
  next: ListsSnapshot,
): ListsSnapshot {
  return {
    ...next,
    initiative:
      next.initiative &&
      takeOver(
        before.initiative,
        unchangedView(before.initiative, next.initiative),
      ),
    items: takeOver(before.items, {
      ...next.items,
      head: takeOver(before.items.head, next.items.head, sameHead),
      groups: unchangedGroups(before.items.groups, next.items.groups),
    }),
    windowNotice:
      next.windowNotice && takeOver(before.windowNotice, next.windowNotice),
    reports: next.reports && unchangedReports(before.reports, next.reports),
    views: takeOverList(
      before.views,
      next.views.map((part) =>
        unchangedView(
          before.views.find(({ key }) => key === part.key),
          part,
        ),
      ),
    ),
    finished: unchangedGroups(before.finished, next.finished),
    search: takeOver(before.search, next.search),
    opened: unchangedOpened(before.opened, next.opened),
  };
}

function unchangedOpened(
  before: OpenedEntry | null,
  next: OpenedEntry | null,
): OpenedEntry | null {
  if (!before || !next || before.key !== next.key) return next;
  if (before.kind === "item" && next.kind === "item")
    return sameItemRow(before.entry, next.entry) ? before : next;
  if (before.kind === "step" && next.kind === "step")
    return sameViewRow(before.entry, next.entry) ? before : next;
  return next;
}

function unchangedGroups(before: ItemGroup[], next: ItemGroup[]): ItemGroup[] {
  return takeOverList(
    before,
    next.map((group) => ({
      ...group,
      rows: takeOverList(
        before.find(({ key }) => key === group.key)?.rows ?? [],
        group.rows,
        sameItemRow,
      ),
    })),
  );
}

function unchangedReports(
  before: ReportsFrame | null,
  next: ReportsFrame,
): ReportsFrame {
  const [group] = unchangedGroups(before ? [before.group] : [], [next.group]);
  return takeOver(before, {
    head: takeOver(before?.head, next.head, sameHead),
    group,
  });
}

function unchangedView(
  before: CustomView | null | undefined,
  next: CustomView,
): CustomView {
  if (!before) return next;
  return {
    ...next,
    head: takeOver(before.head, next.head, sameHead),
    rows: takeOverList(before.rows, next.rows, sameViewRow),
    items: takeOver(before.items, next.items),
  };
}

/* The mark leaves out the title where that is the same in every session. */
function sameHead(before: FrameHead, next: FrameHead): boolean {
  return before.mark === next.mark && before.title === next.title;
}

function sameItemRow(before: ItemEntry, next: ItemEntry): boolean {
  if (before.mark !== next.mark || before.number !== next.number) return false;
  if (!isStored(before) || !isStored(next))
    return isStored(before) === isStored(next);
  return (
    before.agent.text === next.agent.text && sameVersion(before.item, next.item)
  );
}

/* These are outside the mark, and a report shows its time and is asked for by its version. */
function sameVersion(before: Item, next: Item): boolean {
  return (
    before.seq === next.seq &&
    before.createdAt === next.createdAt &&
    before.updatedAt === next.updatedAt
  );
}

/* A module may have made the mark itself, without the number. */
function sameViewRow(before: ViewEntry, next: ViewEntry): boolean {
  return before.mark === next.mark && before.row.number === next.row.number;
}

/* The sections of the place on screen in outline, as they stand from top to bottom. */
export function outlineOf(lists: ListsSnapshot): Outline[] {
  if (lists.place === "items") return itemsOutline(lists);
  return lists.initiative ? [viewOutline(lists.initiative)] : [];
}

function itemsOutline(lists: ListsSnapshot): Outline[] {
  return [
    /* The head of the items is no row that the page is kept in place by. */
    partOutline(
      "items",
      foldedUnder(lists.items.head, lists.items.groups.map(groupOutline)),
    ),
    ...(lists.windowNotice ? [rowOutline(lists.windowNotice)] : []),
    ...(lists.reports
      ? [
          frameOutline(REPORTS, lists.reports.head, [
            groupOutline(lists.reports.group),
          ]),
        ]
      : []),
    ...lists.views.map(viewOutline),
    ...lists.finished.map(groupOutline),
  ];
}

function viewOutline({ key, head, rows }: CustomView): Outline {
  return frameOutline(key, head, rows.map(rowOutline));
}

export function headRowKey(frameKey: string): string {
  return frameKey + "/head";
}

function partOutline(key: string, children: Outline[]): Outline {
  return { key, mark: "", children };
}

/* The head stays to be seen where the frame is closed. */
function frameOutline(key: string, head: FrameHead, body: Outline[]): Outline {
  const headRow = rowOutline({ key: headRowKey(key), mark: head.mark });
  return partOutline(key, [headRow, ...foldedUnder(head, body)]);
}

function foldedUnder({ open }: FrameHead, body: Outline[]): Outline[] {
  return open ? body : body.map((part) => ({ ...part, folded: true }));
}

function groupOutline({ key, open, rows }: ItemGroup): Outline {
  return { ...partOutline(key, rows.map(rowOutline)), folded: !open };
}

function rowOutline({ key, mark }: { key: string; mark: string }): Outline {
  return { key, mark, isRow: true };
}

function readWindowNotice({
  id,
  windowNotice,
}: ListedSession): WindowNotice | null {
  const text = NotificationRules.str(windowNotice);
  if (!text || RowStore.noticesDismissed.value[id]) return null;
  return { key: "window-notice/" + id, mark: text, text };
}

/* ---------- custom views ---------- */

/* `items` are those that its rows may draw. */
function readView(
  session: ListedSession,
  view: ViewModule,
  items: Item[],
): CustomView | null {
  const frame = framedView(session, view);
  if (!frame) return null;
  const key = viewKey(session.id, view);
  const [head, ...rows] = frame.rows;
  const empty = rows.find((row) => row.key === Views.FRAME_KEYS.empty);
  return {
    key,
    view,
    head: headOf(head),
    headKey: head.key,
    empty:
      empty && "text" in empty && typeof empty.text === "string"
        ? empty.text
        : null,
    rows: empty
      ? []
      : rows.map((row) => readViewRow(session.id, key, row, items)),
    items,
  };
}

function headOf({
  rowMark,
  title,
  kind,
  count,
  progress,
  notes,
  open,
}: HeadRow): FrameHead {
  return { mark: rowMark, title, kind, count, progress, notes, open };
}

/* The mark of an item's row is also of the item, because the page adds controls of its own to what
   the module draws. */
function readViewRow(
  sid: string,
  frameKey: string,
  row: ViewRow,
  items: Item[],
): ViewEntry {
  const { itemId } = row;
  if (itemId === undefined)
    return {
      key: frameKey + "/" + row.key,
      mark: row.rowMark,
      row,
      item: null,
    };
  const item = items.find(({ id }) => id === itemId) ?? null;
  return {
    key: SessionFollow.itemKey(sid, itemId),
    mark: JSON.stringify([row.rowMark, ListUpdate.rowMark({ item })]),
    row,
    item,
  };
}

/* ---------- the items ---------- */

/* The items in their groups. */
function readItems(
  session: ListedSession,
): Pick<ListsSnapshot, "items" | "reports" | "finished"> {
  const items = SelectionStore.items.value;
  const numbered = ItemRules.numbered(
    NotificationRules.openActionsAndDecisions(items),
    matches,
  );
  const mirrored = readMirrored(session);
  const prs = ItemRules.pullRequests(items, matches);
  const isOpen = NotificationRules.isOpen;
  const waiting = items
    .filter((item) => item.kind === "waiting" && isOpen(item) && matches(item))
    .sort(ItemRules.byOrder);
  const unread = ItemRules.openReports(items).filter(matches);
  const done = items
    .filter((item) => isDone(item) && matches(item))
    .sort((a, b) =>
      NotificationRules.str(b.resolvedAt).localeCompare(
        NotificationRules.str(a.resolvedAt),
      ),
    );
  /* An ended mirrored item stays in the list for a while and no longer counts. */
  const queueCount =
    numbered.length + mirrored.filter(({ waits }) => waits).length;
  const typed = SelectionStore.query.value.trim();
  const groups: ItemGroup[] = [];
  const reports: ItemGroup[] = [];
  const finished: ItemGroup[] = [];

  function add(
    to: ItemGroup[],
    key: GroupKey,
    entries: { item: Item; n: number | string }[],
    opened?: boolean,
    before: MirroredEntry[] = [],
    count = entries.length,
  ): void {
    if (!before.length && !entries.length) return;
    to.push({
      key,
      count,
      open: opened === undefined || opened || !!typed,
      rows: [
        ...before,
        ...entries.map(({ item, n }) => readEntry(session, item, n)),
      ],
    });
  }

  add(
    groups,
    "queue",
    numbered,
    undefined,
    mirrored.map(({ entry }) => entry),
    queueCount,
  );
  add(groups, "prs", prs.toMerge);
  add(
    groups,
    "waiting",
    waiting.map((item) => ({ item, n: "•" })),
  );
  add(
    reports,
    "reports",
    unread.map((item) => ({ item, n: "•" })),
  );
  add(
    finished,
    "prs-finished",
    prs.finished,
    SelectionStore.finishedPrsOpen.value,
  );
  add(
    finished,
    "done",
    done.map((item) => ({ item, n: item.status === "dropped" ? "×" : "✓" })),
    SelectionStore.doneOpen.value,
  );

  let empty: string | null = null;
  if (!typed && !queueCount && !mirrored.length)
    empty = reportsToRead(session).length
      ? "No decision or action needs you, but there is something to read under “For you”."
      : "Nothing needs you right now.";
  if (typed && !groups.length && !reports.length && !finished.length)
    empty = "No items match “" + typed + "”.";
  const open = !RowStore.itemsFolded.value || !!typed;
  const head = {
    mark: JSON.stringify([queueCount, open]),
    title: "Items",
    kind: null,
    count: queueCount,
    progress: null,
    notes: [],
    open,
  };
  return {
    items: { head, empty, groups },
    reports: reports.length ? reportsFrame(reports[0], !!typed) : null,
    finished,
  };
}

function reportsFrame(group: ItemGroup, typed: boolean): ReportsFrame {
  const open = !RowStore.reportsFolded.value || typed;
  const head = {
    mark: JSON.stringify([group.count, open]),
    title: "For you",
    kind: null,
    count: group.count,
    progress: null,
    notes: [],
    open,
  };
  return { head, group };
}

/* An item of a kind that is a row of a view is done there. */
function isDone(item: Item): boolean {
  const rowsOfViews: unknown[] = Views.itemKinds(Views.registered());
  return (
    item.kind !== "pr" &&
    !rowsOfViews.includes(item.kind) &&
    !NotificationRules.isOpen(item)
  );
}

function readSearch(session: ListedSession): SearchField {
  const items = SelectionStore.items.value;
  const prs = ItemRules.pullRequests(items, () => true);
  const others = items.filter(
    (item) => item.kind !== "pr" && NotificationRules.isOpen(item),
  );
  const done = items.some(isDone);
  return searchField({
    open:
      others.length +
      prs.toMerge.length +
      MirroredItems.open(session, isEnded(session)).length,
    text: SelectionStore.query.value,
    focused: SelectionStore.searchFocused.value,
    unfolded:
      (done && SelectionStore.doneOpen.value) ||
      (prs.finished.length > 0 && SelectionStore.finishedPrsOpen.value),
    findable:
      done ||
      prs.finished.length > 0 ||
      itemViewsOf(session).some((view) => canBeSearched(session, view)),
  });
}

/* The mirrored items of the session that the search finds, as entries of "Needs you". */
function readMirrored(
  session: ListedSession,
): { entry: MirroredEntry; waits: boolean }[] {
  return mirroredEntries(session, (item) =>
    found(MirroredItems.searchText(item)),
  );
}

function mirroredEntries(
  session: ListedSession,
  wanted: (item: ListedItem) => boolean,
): { entry: MirroredEntry; waits: boolean }[] {
  const ended = isEnded(session);
  const open = MirroredItems.open(session, ended);
  const live = controlState(session) === "live";
  return MirroredItems.listed(session, ended)
    .filter(wanted)
    .map((item) => {
      const waits = open.includes(item);
      const openable = waits && live;
      return {
        waits,
        entry: {
          key: SessionFollow.itemKey(session.id, item.id),
          mark: ListUpdate.rowMark({ item: { ...item, openable } }),
          number: "•",
          mirrored: item,
          openable,
        },
      };
    });
}

function readEntry(
  session: ListedSession,
  item: Item,
  number: number | string,
): StoredEntry {
  const key = SessionFollow.itemKey(session.id, item.id);
  const editing = !!RowStore.editing.value[key];
  const delivery =
    editing && NotificationRules.isOpen(item)
      ? null
      : ItemRules.answerDelivery(item, session);
  const close = ItemRules.offersClose(item, delivery);
  return {
    key,
    mark: ListUpdate.rowMark({ item, delivery: { delivery, close }, editing }),
    number,
    item,
    delivery,
    editing,
    close,
    agent: agentControlOf(session.id, item),
  };
}

export function isStored(entry: ItemEntry): entry is StoredEntry {
  return "item" in entry;
}

/* ---------- while the redraw waits ---------- */

const OPEN_GROUPS: GroupKey[] = ["queue", "prs", "waiting"];
const FINISHED_GROUPS: GroupKey[] = ["prs-finished", "done"];

/* `lists` with the rows of the item anew, in the groups they now belong to, and with all that counts
   them. Every other row stays as it is on screen. */
export function withItemAnew(
  lists: ListsSnapshot,
  session: ListedSession,
  of: ItemRef,
): ListsSnapshot {
  const wanted = readLists(session, lists);
  const key = keyOf(of);
  const groups = groupsAnew(
    lists.items.groups,
    wanted.items.groups,
    OPEN_GROUPS,
    key,
  );
  const [reports] = groupsAnew(
    lists.reports ? [lists.reports.group] : [],
    wanted.reports ? [wanted.reports.group] : [],
    [REPORTS],
    key,
  );
  const reportsHead = (wanted.reports ?? lists.reports)?.head;
  return {
    ...lists,
    initiative:
      lists.initiative &&
      viewAnew(lists.initiative, wanted.initiative ?? undefined, of),
    items: takeOver(lists.items, {
      head: wanted.items.head,
      empty: groups.some((group) => group.key === "queue")
        ? null
        : wanted.items.empty,
      groups: takeOver(lists.items.groups, groups),
    }),
    reports:
      reports && reportsHead
        ? takeOver(lists.reports, { head: reportsHead, group: reports })
        : null,
    views: lists.views.map((part) =>
      viewAnew(
        part,
        wanted.views.find((other) => other.key === part.key),
        of,
      ),
    ),
    finished: groupsAnew(lists.finished, wanted.finished, FINISHED_GROUPS, key),
    opened: lists.opened?.key === key ? wanted.opened : lists.opened,
  };
}

function groupsAnew(
  drawn: ItemGroup[],
  wanted: ItemGroup[],
  order: GroupKey[],
  key: string,
): ItemGroup[] {
  return order.flatMap((name) => {
    const next = wanted.find((group) => group.key === name);
    const group = next ?? drawn.find((other) => other.key === name);
    if (!group) return [];
    const before = drawn.find((other) => other.key === name);
    const rows = takeOver(
      before?.rows,
      rowsAnew(before?.rows ?? [], next?.rows ?? [], key),
    );
    if (!rows.length) return [];
    const count = next?.count ?? rows.length;
    return [takeOver(before, { ...group, count, rows })];
  });
}

/* The row `key` goes behind the nearest row above it that is on screen too. */
function rowsAnew(
  drawn: ItemEntry[],
  wanted: ItemEntry[],
  key: string,
): ItemEntry[] {
  const rows = drawn
    .filter((row) => row.key !== key)
    .map((row) => {
      const next = wanted.find((other) => other.key === row.key);
      return next && isStored(row) && isStored(next)
        ? takeOver(row, { ...row, number: next.number })
        : row;
    });
  const at = wanted.findIndex((row) => row.key === key);
  if (at < 0) return rows;
  const above = new Set(wanted.slice(0, at).map((row) => row.key));
  const place = rows.findLastIndex((row) => above.has(row.key)) + 1;
  return [...rows.slice(0, place), wanted[at], ...rows.slice(place)];
}

/* The rows that are of no item may count those that are, or draw the item under a key of their
   own. */
function viewAnew(
  drawn: CustomView,
  wanted: CustomView | undefined,
  of: ItemRef,
): CustomView {
  const key = keyOf(of);
  const shownHere = drawn.rows.some(
    (row) => row.key === key || row.key === rowKeyOf(of),
  );
  if (!wanted || !shownHere) return drawn;
  const rows = drawn.rows.flatMap((row) => {
    const next = wanted.rows.find((other) => other.key === row.key);
    if (row.key === key) return next ?? [];
    return row.item ? row : (next ?? row);
  });
  const item = wanted.items.find((other) => other.id === of.id);
  return takeOver(drawn, {
    ...drawn,
    head: wanted.head,
    empty: rows.length ? null : wanted.empty,
    rows: takeOver(drawn.rows, rows),
    items: takeOver(
      drawn.items,
      drawn.items.map((other) => (item && other.id === of.id ? item : other)),
    ),
  });
}

/* `lists` with only those rows of "Needs you" anew whose tick the session has taken back; null
   without one. `itemNow` gives the item as it is to be shown now. */
export function withTakenBack(
  lists: ListsSnapshot,
  session: ListedSession,
  itemNow: (id: string) => Item | null,
): ListsSnapshot | null {
  const queue = lists.items.groups.find(({ key }) => key === "queue");
  const stale = (queue?.rows ?? []).filter(
    (row) =>
      isStored(row) && ItemRules.tickTakenBack(row.item, itemNow(row.item.id)),
  );
  if (!stale.length) return null;
  const anew = readLists(session, lists);
  const wanted = anew.items.groups.find(({ key }) => key === "queue")?.rows;
  const rows = queue!.rows.map(
    (row) =>
      (stale.includes(row) && wanted?.find(({ key }) => key === row.key)) ||
      row,
  );
  return {
    ...lists,
    items: {
      ...lists.items,
      groups: lists.items.groups.map((group) =>
        group === queue ? { ...group, rows } : group,
      ),
    },
    opened: stale.some(({ key }) => key === lists.opened?.key)
      ? anew.opened
      : lists.opened,
  };
}
