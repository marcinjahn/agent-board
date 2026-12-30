/* Which groups the place of the items has, in which order, and what stands in each. An item is
   whatever a stored board holds, so no field is taken to be well formed. */

import * as ItemRules from "./item-rules.ts";
import type { Delivery, StoredItem } from "./item-rules.ts";
import * as NotificationRules from "./notification-rules.ts";

export type OpenGroupKey = "needs" | "reports" | "prs" | "waiting";

export type FinishedKey = "read-reports" | "finished-items" | "finished-prs";

/* A dialog of the session's terminal, and whether it still waits for the user. */
export type Dialog<Shown> = { shown: Shown; waits: boolean };

export type Member<One, Shown> = { item: One } | { dialog: Shown };

export type FinishedSection<One> = {
  key: FinishedKey;
  items: One[];
  /** How many are left out of `items`. */
  more: number;
};

export type Part<One, Shown, View> =
  | { part: "group"; key: OpenGroupKey; members: Member<One, Shown>[] }
  | { part: "notice" }
  | { part: "view"; view: View }
  | {
      part: "finished";
      /** Of all sections, whole. */
      count: number;
      open: boolean;
      sections: FinishedSection<One>[];
    };

export type GroupFacts<One, Shown, View> = {
  /** All of the session, with the pending changes of the user. */
  items: One[];
  dialogs: Dialog<Shown>[];
  /** What became of what the user gave on an item. */
  deliveryOf: (item: One) => Delivery | null;
  /** The kinds of items that are rows of a custom view and stand there when they are closed. */
  kindsOfViews: readonly unknown[];
  /** The session has a notice of its start. */
  notice: boolean;
  views: View[];
  /** Null while nothing is searched for. */
  search: {
    item: (item: One) => boolean;
    dialog: (dialog: Shown) => boolean;
  } | null;
  finishedOpen: boolean;
  /** The sections of the finished end that show all they have. */
  whole: readonly FinishedKey[];
};

/* How many a section of the finished end shows until the user asks for the rest. */
export const NEWEST = 5;

function takesAnswer({ kind }: StoredItem): boolean {
  return kind === "action" || kind === "decision" || kind === "report";
}

/* When the user or the session was done with it. */
function doneAt(item: StoredItem): string {
  const user = item.user as { at?: unknown } | null | undefined;
  return (
    NotificationRules.str(item.resolvedAt) ||
    NotificationRules.str(user?.at) ||
    NotificationRules.str(item.updatedAt)
  );
}

function newestFirst(a: StoredItem, b: StoredItem): number {
  return (
    doneAt(b).localeCompare(doneAt(a)) ||
    NotificationRules.str(a.id).localeCompare(NotificationRules.str(b.id))
  );
}

/* Whether the user or the session is done with the item. An answer whose delivery is in trouble
   is not done with yet. */
function isDoneWith(item: StoredItem, delivery: Delivery | null): boolean {
  if (!NotificationRules.isOpen(item)) return true;
  return takesAnswer(item) && ItemRules.handedBack(item) && !delivery?.trouble;
}

/* A report that stands among the read ones: closed, or replied to. */
export function isReadReport(
  item: StoredItem,
  delivery: Delivery | null,
): boolean {
  return item.kind === "report" && isDoneWith(item, delivery);
}

type DoneFacts<One> = Pick<
  GroupFacts<One, never, never>,
  "items" | "deliveryOf" | "kindsOfViews"
>;

/* What stands in the finished end besides the pull requests. */
function doneItems<One extends StoredItem>({
  items,
  deliveryOf,
  kindsOfViews,
}: DoneFacts<One>): One[] {
  return items.filter(
    (item) =>
      item.kind !== "pr" &&
      isDoneWith(item, deliveryOf(item)) &&
      (NotificationRules.isOpen(item) || !kindsOfViews.includes(item.kind)),
  );
}

export function hasReadReports<One extends StoredItem>(
  facts: DoneFacts<One>,
): boolean {
  return doneItems(facts).some(({ kind }) => kind === "report");
}

/* A part without a row is left out. */
export function itemParts<One extends StoredItem, Shown, View>(
  facts: GroupFacts<One, Shown, View>,
): Part<One, Shown, View>[] {
  const { items, dialogs, deliveryOf, search } = facts;
  const { isOpen } = NotificationRules;
  const matches = search?.item ?? (() => true);
  const handedBack = items.filter(
    (item) => takesAnswer(item) && isOpen(item) && ItemRules.handedBack(item),
  );
  const inTrouble = (item: One) => !!deliveryOf(item)?.trouble;
  const prs = ItemRules.pullRequests(items, matches);

  function group(
    key: OpenGroupKey,
    found: One[],
    before: Dialog<Shown>[] = [],
  ): Part<One, Shown, View>[] {
    const members: Member<One, Shown>[] = [
      ...before
        .filter(({ shown }) => !search || search.dialog(shown))
        .map(({ shown }) => ({ dialog: shown })),
      ...found.filter(matches).map((item) => ({ item })),
    ];
    return members.length ? [{ part: "group", key, members }] : [];
  }

  function section(key: FinishedKey, found: One[]): FinishedSection<One>[] {
    if (!found.length) return [];
    const whole = !!search || facts.whole.includes(key);
    const shown = whole ? found : found.slice(0, NEWEST);
    return [{ key, items: shown, more: found.length - shown.length }];
  }

  const done = doneItems(facts).filter(matches).sort(newestFirst);
  const readReports = done.filter(({ kind }) => kind === "report");
  const finishedItems = done.filter(({ kind }) => kind !== "report");
  const finishedPrs = prs.finished.map(({ item }) => item);
  const count = done.length + finishedPrs.length;

  return [
    ...group(
      "needs",
      NotificationRules.needsYou(items),
      dialogs.filter(({ waits }) => waits),
    ),
    ...group("reports", NotificationRules.reportsToRead(items)),
    ...(facts.notice ? [{ part: "notice" as const }] : []),
    ...group(
      "prs",
      prs.toMerge.map(({ item }) => item),
    ),
    ...facts.views.map((view) => ({ part: "view" as const, view })),
    ...group(
      "waiting",
      [
        ...handedBack.filter(inTrouble).sort(ItemRules.byOrderThenWaitingTime),
        ...items
          .filter((item) => item.kind === "waiting" && isOpen(item))
          .sort(ItemRules.byOrder),
      ],
      dialogs.filter(({ waits }) => !waits),
    ),
    ...(count
      ? [
          {
            part: "finished" as const,
            count,
            open: facts.finishedOpen || !!search,
            sections: [
              ...section("read-reports", readReports),
              ...section("finished-items", finishedItems),
              ...section("finished-prs", finishedPrs),
            ],
          },
        ]
      : []),
  ];
}

/* Whether the session has opened an item again that the user had answered or ticked. `before` and
   `now` are the item as the board had it and has it. An own tick taken away leaves `done: false`,
   where the session leaves nothing. */
export function askedAgain(before: StoredItem, now: StoredItem): boolean {
  return (
    takesAnswer(now) &&
    before.kind === now.kind &&
    ItemRules.handedBack(before) &&
    NotificationRules.isOpen(now) &&
    !ItemRules.handedBack(now) &&
    !now.user
  );
}
