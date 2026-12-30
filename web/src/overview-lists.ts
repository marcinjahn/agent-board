/* What the Overview is to have below the header of the session, read from the stores once per
   redraw. Its place for the items has them in groups, see itemParts(), with the notice of the
   session's start and the custom views among them. The initiative is a place of its own. */

import { agentControlOf, keyOf, rowKeyOf } from "./item-place.ts";
import type { ItemRef } from "./item-place.ts";
import type { Item } from "./payloads.ts";
import { deploymentsWait, isDeployHub } from "./rules/deploys.ts";
import * as InitiativeSection from "./rules/initiative-section.ts";
import { stepOf } from "./rules/initiative-step.ts";
import type { StepSheet } from "./rules/initiative-step.ts";
import * as ItemGroups from "./rules/item-groups.ts";
import type {
  FinishedKey,
  Member,
  OpenGroupKey,
  Part,
} from "./rules/item-groups.ts";
import * as ItemRules from "./rules/item-rules.ts";
import type { CopyControl, Delivery } from "./rules/item-rules.ts";
import { sameParts } from "./rules/line-parts.ts";
import type { Outline } from "./rules/list-outline.ts";
import * as ListUpdate from "./rules/list-update.ts";
import * as MirroredItems from "./rules/mirrored-items.ts";
import type { ListedItem } from "./rules/mirrored-items.ts";
import * as NotificationRules from "./rules/notification-rules.ts";
import { overviewPlace } from "./rules/places.ts";
import type { OverviewPlace } from "./rules/places.ts";
import { dialogLine, itemLine } from "./rules/row-lines.ts";
import type { RowLine } from "./rules/row-lines.ts";
import { hasAnswerField } from "./rules/opened-item.ts";
import type { ItemState } from "./rules/row-marks.ts";
import { hasSearchField } from "./rules/search-field.ts";
import * as SessionFollow from "./rules/session-follow.ts";
import * as SessionState from "./rules/session-state.ts";
import { takeOver, takeOverList } from "./rules/unchanged.ts";
import { found, matches, searching } from "./search.ts";
import { initiativeView, itemViewsOf } from "./session-places.ts";
import {
  controlState,
  isEnded,
  itemsShown,
  reportsToRead,
  sessionOf,
  sessionShown,
} from "./sessions.ts";
import type { ListedSession } from "./sessions.ts";
import * as BoardStore from "./stores/board.ts";
import * as DeploysStore from "./stores/deploys.ts";
import * as OpenedStore from "./stores/opened.ts";
import type { OpenedRow } from "./stores/opened.ts";
import * as RowStore from "./stores/rows.ts";
import * as SelectionStore from "./stores/selection.ts";
import { canBeSearched, detailOf, framedView, viewKey } from "./view-frames.ts";
import * as Views from "./views.ts";
import type {
  Figure,
  HeadRow,
  Progress,
  ShownNote,
  ViewModule,
  ViewRow,
} from "./views.ts";

export type StoredEntry = {
  key: string;
  mark: string;
  /** Which mark its row begins with. */
  state: ItemState;
  line: RowLine;
  item: Item;
  /** What is said of the user's answer; null where the item has the answer controls or nothing to
      say. */
  delivery: Delivery | null;
  /** The user has opened the answer field. */
  editing: boolean;
  /** The item can be closed beside what became of the answer. */
  close: boolean;
  agent: CopyControl;
};

/* A dialog open in the session's terminal, or one that just ended. */
export type MirroredEntry = {
  key: string;
  mark: string;
  state: ItemState;
  line: RowLine;
  mirrored: ListedItem;
  /** The item has the button to the Control view. */
  openable: boolean;
};

export type ItemEntry = StoredEntry | MirroredEntry;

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
  figures: Figure[] | null;
  notes: ShownNote[];
  foldable: boolean;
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

/* The initiative in its place, `rows` being those that are in sight. */
export type InitiativeView = CustomView & {
  /** Why the plan could not be fetched, while there is none to show. */
  failure: string | null;
  /** What the completed phases are folded under, by the `key` of its fold; null without any. */
  end: { key: string; count: number; open: boolean } | null;
};

/* What the server says of the start of the session, until the user dismisses it. */
export type WindowNotice = { key: string; mark: string; text: string };

export type GroupPart = { kind: "group"; key: OpenGroupKey; rows: ItemEntry[] };

/* One fold of finished things. */
export type FinishedPart = {
  kind: "finished";
  key: FinishedKey;
  count: number;
  open: boolean;
  rows: ItemEntry[];
  /** How many older ones are left out. */
  more: number;
};

/* What stands in the place of the items, from top to bottom. */
export type ItemsPart =
  | GroupPart
  | { kind: "notice"; key: string; notice: WindowNotice }
  | { kind: "view"; key: string; view: CustomView }
  | FinishedPart;

export type OpenedItem = {
  kind: "item";
  key: string;
  entry: ItemEntry;
  /** The board has the item no more. It stays open as it was for the text typed there. */
  gone: boolean;
};

/* A phase or a task of the initiative. */
export type OpenedStep = {
  kind: "step";
  key: string;
  mark: string;
  step: StepSheet;
};

/* The row that is open by itself. */
export type OpenedEntry = OpenedItem | OpenedStep;

export type ListsSnapshot = {
  sid: string;
  /** The one whose content is on screen; the other's is there out of sight. */
  place: OverviewPlace;
  /** Another number each time the lists of a place come on screen. */
  shownAs: number;
  /** Null where the session has none. */
  initiative: InitiativeView | null;
  /** The row that opens the deploys heads the items: the session is their hub. */
  deploys: boolean;
  parts: ItemsPart[];
  /** The sentence that says there is nothing, or nothing found; else null. */
  empty: string | null;
  /** The search field heads the items. */
  search: boolean;
  query: string;
  /** Null where none is open, or the page has no such row in this place any more. */
  opened: OpenedEntry | null;
};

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
  const initiative = readInitiative(session);
  const parts = readParts(session);
  const row = OpenedStore.opened.value;
  const next = {
    sid: session.id,
    place,
    shownAs: same?.place === place ? same.shownAs : ++timesShown,
    initiative,
    deploys:
      isDeployHub(session) &&
      DeploysStore.summary.value !== null &&
      !searching(),
    parts,
    empty: emptySentence(session, parts),
    search: readSearch(session),
    query: SelectionStore.query.value,
    opened:
      readOpened(session, place, row) ??
      (place === "items" && row && before?.opened?.key === row.key
        ? withoutItem(before.opened)
        : null),
  };
  return before ? withUnchanged(before, next) : next;
}

/* `lists` with `row` as the open one, and all else as it is. `last` is how it was open before, for
   an item that the board may have no more. */
export function withOpened(
  lists: ListsSnapshot,
  session: ListedSession,
  row: OpenedRow,
  last: OpenedEntry | null = null,
): ListsSnapshot {
  const opened =
    readOpened(session, lists.place, row) ??
    (lists.place === "items" && last?.key === row.key
      ? withoutItem(last)
      : null);
  return { ...lists, opened: unchangedOpened(lists.opened, opened) };
}

/* What stays open of an item that the board has no more: with nothing typed in its field, nothing. */
function withoutItem(last: OpenedEntry): OpenedItem | null {
  if (last.kind !== "item" || !isStored(last.entry)) return null;
  const typed = (RowStore.drafts.value[last.key] ?? "").trim();
  if (!typed || !hasAnswerField(last.entry)) return null;
  return { ...last, gone: true };
}

/* The mark of the item's own row, wherever the user is; null without the item. */
export function markOf(of: ItemRef): string | null {
  const session = sessionOf(of.sid);
  const item = itemsShown(of.sid).find(({ id }) => id === of.id);
  return session && item ? readEntry(session, item).mark : null;
}

/* A search that does not find the row leaves it open, and so does a fold that takes it away. */
function readOpened(
  session: ListedSession,
  place: OverviewPlace,
  row: OpenedRow | null,
): OpenedEntry | null {
  if (row?.sid !== session.id) return null;
  const { kind, key } = row;
  if (kind === "step")
    return place === "initiative" ? readOpenedStep(session, key) : null;
  if (place !== "items") return null;
  const hasKey = ({ id }: { id: string }) =>
    SessionFollow.itemKey(session.id, id) === key;
  const item = itemsShown(session.id).find(hasKey);
  if (item) return { kind, key, entry: readEntry(session, item), gone: false };
  const entry = mirroredEntries(session).find((other) => other.key === key);
  return entry ? { kind, key, entry, gone: false } : null;
}

function readOpenedStep(
  session: ListedSession,
  key: string,
): OpenedStep | null {
  const view = initiativeView(session);
  const { initiative } = session;
  if (!view || !InitiativeSection.isSummary(initiative)) return null;
  const plan = InitiativeSection.planOf(initiative, detailOf(session, view));
  const frame = viewKey(session.id, view) + "/";
  if (!plan || !key.startsWith(frame)) return null;
  const step = stepOf(plan, key.slice(frame.length), itemsShown(session.id));
  return step && { kind: "step", key, mark: JSON.stringify(step), step };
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
      takeOver(before.initiative, {
        ...unchangedView(before.initiative, next.initiative),
        end: next.initiative.end
          ? takeOver(before.initiative?.end, next.initiative.end)
          : null,
      }),
    parts: takeOverList(
      before.parts,
      next.parts.map((part) =>
        unchangedPart(
          before.parts.find(({ key }) => key === part.key),
          part,
        ),
      ),
    ),
    opened: unchangedOpened(before.opened, next.opened),
  };
}

function unchangedOpened(
  before: OpenedEntry | null,
  next: OpenedEntry | null,
): OpenedEntry | null {
  if (!before || !next || before.key !== next.key) return next;
  if (before.kind === "item" && next.kind === "item")
    return before.gone === next.gone && sameItemRow(before.entry, next.entry)
      ? before
      : next;
  if (before.kind === "step" && next.kind === "step")
    return before.mark === next.mark ? before : next;
  return next;
}

function unchangedPart(
  before: ItemsPart | undefined,
  next: ItemsPart,
): ItemsPart {
  if (before?.kind === "group" && next.kind === "group")
    return { ...next, rows: takeOverList(before.rows, next.rows, sameItemRow) };
  if (before?.kind === "notice" && next.kind === "notice")
    return { ...next, notice: takeOver(before.notice, next.notice) };
  if (before?.kind === "view" && next.kind === "view")
    return {
      ...next,
      view: takeOver(before.view, unchangedView(before.view, next.view)),
    };
  if (before?.kind === "finished" && next.kind === "finished")
    return { ...next, rows: takeOverList(before.rows, next.rows, sameItemRow) };
  return next;
}

function unchangedView<View extends CustomView>(
  before: CustomView | null | undefined,
  next: View,
): View {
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

/* The state and the line also tell what is outside the mark: whether the item is asked again, and
   what became of an answer that is being changed. */
function sameItemRow(before: ItemEntry, next: ItemEntry): boolean {
  if (
    before.mark !== next.mark ||
    before.state !== next.state ||
    before.line.ref !== next.line.ref ||
    !sameParts(before.line.parts, next.line.parts)
  )
    return false;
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
  if (lists.place === "items") return lists.parts.map(itemsPartOutline);
  return lists.initiative ? [viewOutline(lists.initiative)] : [];
}

function itemsPartOutline(part: ItemsPart): Outline {
  if (part.kind === "notice") return rowOutline(part.notice);
  if (part.kind === "view") return viewOutline(part.view);
  if (part.kind === "group")
    return partOutline(part.key, part.rows.map(rowOutline));
  return partOutline(part.key, foldedUnder(part, part.rows.map(rowOutline)));
}

/* The head stays to be seen where the frame is closed. */
function viewOutline({ key, head, rows }: CustomView): Outline {
  const headRow = rowOutline({ key: headRowKey(key), mark: head.mark });
  return partOutline(key, [
    headRow,
    ...foldedUnder(head, rows.map(rowOutline)),
  ]);
}

export function headRowKey(frameKey: string): string {
  return frameKey + "/head";
}

function partOutline(key: string, children: Outline[]): Outline {
  return { key, mark: "", children };
}

function foldedUnder({ open }: { open: boolean }, body: Outline[]): Outline[] {
  return open ? body : body.map((part) => ({ ...part, folded: true }));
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

/* Its rows are of no items, so a change of one is no change of it. What the completed phases are
   folded under is the page's own button and none of the rows. */
function readInitiative(session: ListedSession): InitiativeView | null {
  const view = initiativeView(session);
  const read = view && readView(session, view, []);
  if (!read) return null;
  const { isCompletedRow } = InitiativeSection;
  const end = read.rows.map(({ row }) => row).find(isCompletedRow);
  const waits = read.rows.some(
    ({ row }) => "kind" in row && row.kind === "loading",
  );
  return {
    ...read,
    rows: read.rows.filter(({ row }) => !isCompletedRow(row)),
    failure: waits ? (BoardStore.detailFailures.value[read.key] ?? null) : null,
    end: end ? { key: end.key, count: end.count, open: end.open } : null,
  };
}

function headOf({
  rowMark,
  title,
  kind,
  count,
  progress,
  figures,
  notes,
  foldable,
  open,
}: HeadRow): FrameHead {
  return {
    mark: rowMark,
    title,
    kind,
    count,
    progress,
    figures,
    notes,
    foldable,
    open,
  };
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

/* What the rules of the groups know of the items themselves. */
function itemFacts(session: ListedSession) {
  return {
    items: SelectionStore.items.value,
    deliveryOf: (item: Item) => ItemRules.answerDelivery(item, session),
    kindsOfViews: Views.itemKinds(Views.registered()),
  };
}

function readParts(session: ListedSession): ItemsPart[] {
  const notice = readWindowNotice(session);
  const parts = ItemGroups.itemParts({
    ...itemFacts(session),
    dialogs: mirroredEntries(session).map((entry) => ({
      shown: entry,
      waits: entry.state === "needs",
    })),
    notice: notice !== null,
    views: itemViewsOf(session).flatMap(
      (view) => readView(session, view, itemsShown(session.id)) ?? [],
    ),
    search: searching()
      ? {
          item: matches,
          dialog: ({ mirrored }) => found(MirroredItems.searchText(mirrored)),
        }
      : null,
    finishedOpen: SelectionStore.finishedOpen.value,
    whole: SelectionStore.finishedWhole.value,
  });
  return parts.flatMap((part) => readPart(session, notice, part));
}

function readPart(
  session: ListedSession,
  notice: WindowNotice | null,
  part: Part<Item, MirroredEntry, CustomView>,
): ItemsPart[] {
  if (part.part === "notice")
    return notice ? [{ kind: "notice", key: notice.key, notice }] : [];
  if (part.part === "view") {
    const drawn = part.view;
    return [{ kind: "view", key: drawn.key, view: drawn }];
  }
  if (part.part === "group") {
    const entryOf = (member: Member<Item, MirroredEntry>) =>
      "item" in member ? readEntry(session, member.item) : member.dialog;
    return [{ kind: "group", key: part.key, rows: part.members.map(entryOf) }];
  }
  const { key, count, open, items, more } = part;
  const rows = items.map((item) => readEntry(session, item));
  return [{ kind: "finished", key, count, open, rows, more }];
}

/* Whether the group of what needs the user is in sight. */
function showsNeed(parts: ItemsPart[]): boolean {
  return parts.some(({ kind, key }) => kind === "group" && key === "needs");
}

/* A search finds a read report by its title alone, which a reader who remembers its text should
   know. */
function noMatchSentence(session: ListedSession): string {
  const none = "No items match “" + SelectionStore.query.value.trim() + "”.";
  return ItemGroups.hasReadReports(itemFacts(session))
    ? none + " The texts of read reports are not searched."
    : none;
}

function emptySentence(
  session: ListedSession,
  parts: ItemsPart[],
): string | null {
  if (searching())
    return parts.some(({ kind }) => kind !== "notice")
      ? null
      : noMatchSentence(session);
  if (showsNeed(parts)) return null;
  const toRead = reportsToRead(session).length > 0;
  const waits = isDeployHub(session)
    ? deploymentsWait(DeploysStore.summary.value)
    : null;
  const shown = sessionShown(session);
  if (shown.state === "error")
    return stopSentence(session, shown, waits, toRead);
  if (waits)
    return ["Nothing here needs you.", waits, toRead && TO_READ]
      .filter(Boolean)
      .join(" ");
  return toRead
    ? "Nothing needs you, but there is something to read below."
    : "Nothing needs you right now.";
}

const TO_READ = "There is something to read below.";

/* A stop on an error waits for the user although no item says so. `waits` says it of the
   deployments that do. */
function stopSentence(
  session: ListedSession,
  shown: SessionState.ShownState,
  waits: string | null,
  toRead: boolean,
): string {
  return [
    SessionState.stateWords(shown) + ".",
    controlState(session) === "live" &&
      "A message in Control lets it try again.",
    waits,
    toRead && TO_READ,
  ]
    .filter(Boolean)
    .join(" ");
}

function readSearch(session: ListedSession): boolean {
  return hasSearchField({
    items:
      SelectionStore.items.value.length +
      MirroredItems.listed(session, isEnded(session)).length,
    views: itemViewsOf(session).some((view) => canBeSearched(session, view)),
    text: SelectionStore.query.value,
    focused: SelectionStore.searchFocused.value,
  });
}

function mirroredEntries(session: ListedSession): MirroredEntry[] {
  const ended = isEnded(session);
  const open = MirroredItems.open(session, ended);
  const live = controlState(session) === "live";
  return MirroredItems.listed(session, ended).map((item) => {
    const waits = open.includes(item);
    const openable = waits && live;
    return {
      key: SessionFollow.itemKey(session.id, item.id),
      mark: ListUpdate.rowMark({ item: { ...item, openable } }),
      state: waits ? "needs" : "open",
      line: dialogLine(item),
      mirrored: item,
      openable,
    };
  });
}

function readEntry(session: ListedSession, item: Item): StoredEntry {
  const key = SessionFollow.itemKey(session.id, item.id);
  const editing = !!RowStore.editing.value[key];
  const given = ItemRules.answerDelivery(item, session);
  const delivery = editing && NotificationRules.isOpen(item) ? null : given;
  const close = ItemRules.offersClose(item, delivery);
  return {
    key,
    mark: ListUpdate.rowMark({ item, delivery: { delivery, close }, editing }),
    state: stateOf(item, given),
    line: itemLine(item, given, !!RowStore.askedAgain.value[key]),
    item,
    delivery,
    editing,
    close,
    agent: agentControlOf(session.id, item),
  };
}

function stateOf(item: Item, delivery: Delivery | null): ItemState {
  if (ItemRules.isFinishedPr(item))
    return item.prState === "closed" || item.status === "dropped"
      ? "dropped"
      : "done";
  if (!NotificationRules.isOpen(item))
    return item.status === "dropped" ? "dropped" : "done";
  if (NotificationRules.needsYou([item]).length) return "needs";
  return delivery && !delivery.trouble ? "done" : "open";
}

export function isStored(entry: ItemEntry): entry is StoredEntry {
  return "item" in entry;
}

/* ---------- while the redraw waits ---------- */

/* `lists` with the rows of the item anew, in the groups they now belong to, and with all that counts
   them. Every other row stays as it is on screen. */
export function withItemAnew(
  lists: ListsSnapshot,
  session: ListedSession,
  of: ItemRef,
): ListsSnapshot {
  const wanted = readLists(session, lists);
  const key = keyOf(of);
  const parts = takeOver(lists.parts, partsAnew(lists.parts, wanted.parts, of));
  return {
    ...lists,
    parts,
    empty: showsNeed(parts) ? null : wanted.empty,
    opened: lists.opened?.key === key ? wanted.opened : lists.opened,
  };
}

/* The parts of both, in the order of itemParts(). */
function partsAnew(
  drawn: ItemsPart[],
  wanted: ItemsPart[],
  of: ItemRef,
): ItemsPart[] {
  const key = keyOf(of);
  const group = (name: OpenGroupKey) =>
    groupAnew(name, groupOf(drawn, name), groupOf(wanted, name), key);
  const views = drawn.flatMap((part) => {
    if (part.kind !== "view") return [];
    const next = wanted.find((other) => other.key === part.key);
    const view = viewAnew(
      part.view,
      next?.kind === "view" ? next.view : undefined,
      of,
    );
    return [takeOver(part, { ...part, view })];
  });
  return [
    ...group("needs"),
    ...group("reports"),
    ...drawn.filter(({ kind }) => kind === "notice"),
    ...group("prs"),
    ...views,
    ...group("waiting"),
    ...FINISHED.flatMap((name) =>
      finishedAnew(
        name,
        finishedOf(drawn, name),
        finishedOf(wanted, name),
        key,
      ),
    ),
  ];
}

function groupOf(
  parts: ItemsPart[],
  name: OpenGroupKey,
): GroupPart | undefined {
  return parts.find(
    (part): part is GroupPart => part.kind === "group" && part.key === name,
  );
}

function finishedOf(
  parts: ItemsPart[],
  name: FinishedKey,
): FinishedPart | undefined {
  return parts.find(
    (part): part is FinishedPart =>
      part.kind === "finished" && part.key === name,
  );
}

function groupAnew(
  name: OpenGroupKey,
  drawn: GroupPart | undefined,
  wanted: GroupPart | undefined,
  key: string,
): GroupPart[] {
  const rows = rowsAnew(drawn?.rows ?? [], wanted?.rows ?? [], key);
  if (!rows.length) return [];
  return [takeOver(drawn, { kind: "group", key: name, rows })];
}

const FINISHED: FinishedKey[] = [
  "read-reports",
  "finished-items",
  "finished-prs",
];

/* A fold that does not show all it has keeps to its number of rows. */
function finishedAnew(
  name: FinishedKey,
  drawn: FinishedPart | undefined,
  wanted: FinishedPart | undefined,
  key: string,
): FinishedPart[] {
  const anew = rowsAnew(drawn?.rows ?? [], wanted?.rows ?? [], key);
  const rows = wanted?.more ? anew.slice(0, wanted.rows.length) : anew;
  const part = wanted ?? drawn;
  if (!part || !rows.length) return [];
  const more = wanted?.more
    ? wanted.rows.length + wanted.more - rows.length
    : 0;
  return [
    takeOver(drawn, {
      kind: "finished",
      key: name,
      count: rows.length + more,
      open: part.open,
      rows: takeOver(drawn?.rows, rows),
      more,
    }),
  ];
}

/* The row `key` goes behind the nearest row above it that is on screen too. */
function rowsAnew(
  drawn: ItemEntry[],
  wanted: ItemEntry[],
  key: string,
): ItemEntry[] {
  const rows = drawn.filter((row) => row.key !== key);
  const at = wanted.findIndex((row) => row.key === key);
  const above = new Set(wanted.slice(0, at).map((row) => row.key));
  const place = rows.findLastIndex((row) => above.has(row.key)) + 1;
  return takeOver(
    drawn,
    at < 0 ? rows : [...rows.slice(0, place), wanted[at], ...rows.slice(place)],
  );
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

/* `lists` with only those rows anew whose answer or tick the session has taken back, back among what
   needs the user; null without one. `itemNow` gives the item as it is to be shown now. */
export function withTakenBack(
  lists: ListsSnapshot,
  session: ListedSession,
  itemNow: (id: string) => Item | null,
): ListsSnapshot | null {
  const stale = lists.parts.flatMap(itemRowsOf).flatMap((row) => {
    const now = isStored(row) ? itemNow(row.item.id) : null;
    return isStored(row) && now && ItemGroups.askedAgain(row.item, now)
      ? [{ sid: session.id, id: now.id }]
      : [];
  });
  if (!stale.length) return null;
  return stale.reduce((drawn, of) => withItemAnew(drawn, session, of), lists);
}

/* The row of an item among the page's own groups. */
export function itemEntryOf(
  lists: ListsSnapshot,
  key: string,
): ItemEntry | undefined {
  return lists.parts.flatMap(itemRowsOf).find((entry) => entry.key === key);
}

function itemRowsOf(part: ItemsPart): ItemEntry[] {
  return part.kind === "group" || part.kind === "finished" ? part.rows : [];
}
