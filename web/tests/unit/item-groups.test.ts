import assert from "node:assert";
import { test } from "vitest";

import {
  askedAgain,
  hasReadReports,
  itemParts,
  NEWEST,
  type GroupFacts,
  type FinishedKey,
  type Part,
} from "../../src/rules/item-groups.ts";
import * as ItemRules from "../../src/rules/item-rules.ts";
import type { StoredItem } from "../../src/rules/item-rules.ts";
import * as NotificationRules from "../../src/rules/notification-rules.ts";

type Facts = GroupFacts<StoredItem, string, string>;

const LIVE = { live: true };

const item = (id: string, kind: string, more: StoredItem = {}): StoredItem => ({
  id,
  kind,
  title: "Title of " + id,
  status: "open",
  order: 0,
  createdAt: "2026-03-01T10:00:00Z",
  ...more,
});

const parts = (facts: Partial<Facts>) =>
  itemParts<StoredItem, string, string>({
    items: [],
    dialogs: [],
    deliveryOf: (one) => ItemRules.answerDelivery(one, LIVE),
    kindsOfViews: ["deploy"],
    notice: false,
    views: [],
    search: null,
    finishedOpen: [],
    whole: [],
    ...facts,
  });

/* Each part as its name and the ids in it. */
function outline(found: Part<StoredItem, string, string>[]) {
  return found.map((part) => {
    if (part.part === "notice") return ["notice"];
    if (part.part === "view") return ["view", part.view];
    if (part.part === "group")
      return [
        part.key,
        ...part.members.map((one) =>
          "item" in one ? one.item.id : one.dialog,
        ),
      ];
    return [part.key, ...part.items.map(({ id }) => id)];
  });
}

const folds = (found: Part<StoredItem, string, string>[]) =>
  found.filter((one) => one.part === "finished");

function foldOf(found: Part<StoredItem, string, string>[], key: FinishedKey) {
  const fold = folds(found).find((one) => one.key === key);
  assert.ok(fold, key);
  return fold;
}

const search = (text: string): Facts["search"] => ({
  item: (one) => ItemRules.found(ItemRules.searchText(one), [text]),
  dialog: (shown) => shown.includes(text),
});

test("the groups stand in one fixed order", () => {
  const found = parts({
    items: [
      item("closed-pr", "pr", { prState: "merged" }),
      item("closed", "action", { status: "done" }),
      item("wait", "waiting"),
      item("pr", "pr", { prState: "open" }),
      item("report", "report"),
      item("decision", "decision"),
    ],
    dialogs: [{ shown: "dialog", waits: true }],
    notice: true,
    views: ["first", "second"],
  });
  assert.deepStrictEqual(outline(found), [
    ["needs", "dialog", "decision"],
    ["reports", "report"],
    ["notice"],
    ["prs", "pr"],
    ["view", "first"],
    ["view", "second"],
    ["waiting", "wait"],
    ["finished-items", "closed"],
    ["finished-prs", "closed-pr"],
  ]);
});

test("a group without a row is left out", () => {
  assert.deepStrictEqual(parts({}), []);
  assert.deepStrictEqual(outline(parts({ items: [item("wait", "waiting")] })), [
    ["waiting", "wait"],
  ]);
});

test("the pull requests stand in merge order, and the finished ones in their fold at the end", () => {
  const items = [
    item("second", "pr", { order: 2, prState: "open" }),
    item("merged", "pr", { order: 0, prState: "merged" }),
    item("first", "pr", { order: 1, prState: "draft" }),
  ];
  assert.deepStrictEqual(outline(parts({ items })), [
    ["prs", "first", "second"],
    ["finished-prs", "merged"],
  ]);
});

test("an answered item leaves what needs the user for the finished ones, a report for its own fold", () => {
  const items = [
    item("answered", "decision", {
      user: { answer: "Yes" },
      typed: "delivered",
      pending: true,
    }),
    item("ticked", "action", { user: { done: true } }),
    item("replied", "report", { user: { answer: "Thanks" } }),
    item("open", "decision"),
  ];
  const found = outline(parts({ items }));
  assert.deepStrictEqual(found[0], ["needs", "open"]);
  assert.deepStrictEqual(found.slice(1), [
    ["read-reports", "replied"],
    ["finished-items", "answered", "ticked"],
  ]);
});

/* Each fold as its key, the ids it shows, how many more it has and its number. */
const foldsOf = (found: Part<StoredItem, string, string>[]) =>
  folds(found).map(({ key, items, more, count }) => [
    key,
    items.map(({ id }) => id),
    more,
    count,
  ]);

test("the read reports, the other finished items and the pull requests have a fold each, in this order", () => {
  const closed = (day: number): StoredItem => ({
    status: "done",
    resolvedAt: `2026-03-0${day}T10:00:00Z`,
  });
  const items = [
    item("merged", "pr", { prState: "merged" }),
    item("ticked", "action", closed(1)),
    item("read-first", "report", closed(2)),
    item("read-last", "report", closed(4)),
    item("dropped", "report", { ...closed(3), status: "dropped" }),
    item("unread", "report"),
  ];
  assert.deepStrictEqual(foldsOf(parts({ items })), [
    ["read-reports", ["read-last", "dropped", "read-first"], 0, 3],
    ["finished-items", ["ticked"], 0, 1],
    ["finished-prs", ["merged"], 0, 1],
  ]);
});

test("a fold without a row is left out", () => {
  const only = (one: StoredItem) =>
    folds(parts({ items: [one] })).map(({ key }) => key);
  assert.deepStrictEqual(only(item("r", "report", { status: "done" })), [
    "read-reports",
  ]);
  assert.deepStrictEqual(only(item("a", "action", { status: "done" })), [
    "finished-items",
  ]);
  assert.deepStrictEqual(only(item("p", "pr", { prState: "merged" })), [
    "finished-prs",
  ]);
});

test("a replied report is read unless the delivery of its reply is in trouble", () => {
  const replied = (id: string, typed: string) =>
    item(id, "report", {
      user: { answer: "Thanks" },
      pending: true,
      typed,
    });
  const found = parts({
    items: [replied("sent", "sending"), replied("failed", "failed")],
  });
  assert.deepStrictEqual(outline(found), [
    ["waiting", "failed"],
    ["read-reports", "sent"],
  ]);
});

test("a read report of a kind that a view draws is left to the view", () => {
  const items = [item("read", "report", { status: "done" })];
  assert.deepStrictEqual(parts({ items, kindsOfViews: ["report"] }), []);
  assert.strictEqual(
    hasReadReports({
      items,
      deliveryOf: () => null,
      kindsOfViews: ["report"],
    }),
    false,
  );
  assert.strictEqual(
    hasReadReports({ items, deliveryOf: () => null, kindsOfViews: [] }),
    true,
  );
});

test("an answer whose delivery is in trouble waits in sight, not among the finished", () => {
  const items = [
    item("failed", "decision", {
      user: { answer: "Yes" },
      typed: "failed",
      pending: true,
    }),
    item("wait", "waiting"),
  ];
  assert.deepStrictEqual(outline(parts({ items })), [
    ["waiting", "failed", "wait"],
  ]);
});

test("an item whose answer was taken back needs the user again", () => {
  assert.deepStrictEqual(
    outline(parts({ items: [item("again", "action", { user: null })] })),
    [["needs", "again"]],
  );
});

test("a dialog that has ended waits with the others and needs nobody", () => {
  const dialogs = [
    { shown: "ended", waits: false },
    { shown: "open", waits: true },
  ];
  assert.deepStrictEqual(outline(parts({ dialogs })), [
    ["needs", "open"],
    ["waiting", "ended"],
  ]);
});

test("the first two groups hold as many rows as the session's count says", () => {
  const items = [
    item("a", "decision"),
    item("b", "action"),
    item("c", "action", { user: { done: true } }),
    item("d", "report"),
    item("e", "report", { user: { answer: "Seen" } }),
    item("f", "decision", { status: "done" }),
  ];
  const [needs, reports] = outline(parts({ items }));
  assert.strictEqual(
    needs.length - 1,
    NotificationRules.needsYou(items).length,
  );
  assert.strictEqual(
    reports.length - 1,
    NotificationRules.reportsToRead(items).length,
  );
});

test("closed rows of a view are not repeated among the finished items", () => {
  assert.deepStrictEqual(
    parts({ items: [item("deployed", "deploy", { status: "done" })] }),
    [],
  );
});

test("each fold is closed until it is opened, by its own key and no other", () => {
  const items = [
    item("read", "report", { status: "done" }),
    item("closed", "action", { status: "done" }),
    item("merged", "pr", { prState: "merged" }),
  ];
  const keys: FinishedKey[] = [
    "read-reports",
    "finished-items",
    "finished-prs",
  ];
  const openWith = (finishedOpen: FinishedKey[]) =>
    folds(parts({ items, finishedOpen }))
      .filter(({ open }) => open)
      .map(({ key }) => key);
  assert.deepStrictEqual(openWith([]), []);
  for (const key of keys) assert.deepStrictEqual(openWith([key]), [key]);
  assert.deepStrictEqual(openWith(keys), keys);
});

test("a fold shows its newest and counts all until it is shown whole", () => {
  const items = Array.from({ length: NEWEST + 2 }, (_, index) =>
    item("done-" + index, "action", {
      status: "done",
      resolvedAt: "2026-03-0" + (index + 1) + "T10:00:00Z",
    }),
  );
  const short = foldOf(parts({ items }), "finished-items");
  assert.strictEqual(short.count, NEWEST + 2);
  assert.strictEqual(short.more, 2);
  assert.deepStrictEqual(
    short.items.map(({ id }) => id),
    ["done-6", "done-5", "done-4", "done-3", "done-2"],
  );

  const whole = foldOf(
    parts({ items, whole: ["finished-items"] }),
    "finished-items",
  );
  assert.strictEqual(whole.count, NEWEST + 2);
  assert.strictEqual(whole.more, 0);
  assert.strictEqual(whole.items.length, NEWEST + 2);
});

test("each fold shows its newest and is shown whole by itself", () => {
  const over = (name: string, kind: string, more: StoredItem) =>
    Array.from({ length: NEWEST + 2 }, (_, index) =>
      item(name + index, kind, { order: index, ...more }),
    );
  const items = [
    ...over("read-", "report", { status: "done" }),
    ...over("done-", "action", { status: "done" }),
    ...over("pr-", "pr", { prState: "merged" }),
  ];
  const shown = (whole: FinishedKey[]) =>
    folds(parts({ items, whole })).map(({ items, more, count }) => [
      items.length,
      more,
      count,
    ]);
  const cut = [NEWEST, 2, NEWEST + 2];
  const all = [NEWEST + 2, 0, NEWEST + 2];
  assert.deepStrictEqual(shown([]), [cut, cut, cut]);
  assert.deepStrictEqual(shown(["read-reports"]), [all, cut, cut]);
  assert.deepStrictEqual(shown(["finished-items"]), [cut, all, cut]);
  assert.deepStrictEqual(shown(["finished-prs"]), [cut, cut, all]);
});

test("a search looks through every group, opens each fold with a match and counts the matches", () => {
  const closed = Array.from({ length: NEWEST + 1 }, (_, index) =>
    item("closed-" + index, "action", {
      status: "done",
      title: "Rotate the lamp",
    }),
  );
  const found = parts({
    items: [
      item("near", "decision", { title: "Which lamp" }),
      item("far", "decision", { title: "Which chair" }),
      item("lamp-pr", "pr", { prState: "merged", title: "A lamp" }),
      item("lamp-report", "report", { status: "done", title: "The lamp" }),
      item("chair-report", "report", { status: "done", title: "The chair" }),
      ...closed,
    ],
    dialogs: [
      { shown: "a lamp waits", waits: true },
      { shown: "a chair waits", waits: true },
    ],
    search: search("lamp"),
  });
  assert.deepStrictEqual(outline(found)[0], ["needs", "a lamp waits", "near"]);
  assert.deepStrictEqual(
    folds(found).map(({ key, open, items, more, count }) => [
      key,
      open,
      items.length,
      more,
      count,
    ]),
    [
      ["read-reports", true, 1, 0, 1],
      ["finished-items", true, NEWEST + 1, 0, NEWEST + 1],
      ["finished-prs", true, 1, 0, 1],
    ],
  );
  assert.deepStrictEqual(
    folds(
      parts({
        items: [...closed, item("r", "report", { status: "done" })],
        search: search("rotate"),
      }),
    ).map(({ key }) => key),
    ["finished-items"],
  );
  assert.deepStrictEqual(parts({ items: closed, search: search("chair") }), []);
});

test("an item is asked again once the session has opened it anew without what the user gave", () => {
  const ticked = item("a", "action", { user: { done: true } });
  assert.strictEqual(askedAgain(ticked, item("a", "action")), true);
  assert.strictEqual(
    askedAgain(
      item("b", "decision", { status: "done", user: { answer: "Yes" } }),
      item("b", "decision"),
    ),
    true,
  );
});

test("an own tick taken away, a closed item and one never answered are not asked again", () => {
  const ticked = item("a", "action", { user: { done: true } });
  assert.strictEqual(
    askedAgain(ticked, item("a", "action", { user: { done: false } })),
    false,
  );
  assert.strictEqual(
    askedAgain(ticked, item("a", "action", { status: "done" })),
    false,
  );
  assert.strictEqual(
    askedAgain(item("a", "action"), item("a", "action")),
    false,
  );
  assert.strictEqual(askedAgain(ticked, ticked), false);
});
