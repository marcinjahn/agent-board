import assert from "node:assert";
import { test } from "vitest";

import {
  askedAgain,
  hasReadReports,
  itemParts,
  NEWEST,
  type GroupFacts,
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
    finishedOpen: false,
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
    return [
      "finished",
      ...part.sections.flatMap(({ items }) => items.map(({ id }) => id)),
    ];
  });
}

function finishedOf(found: Part<StoredItem, string, string>[]) {
  const part = found.find((one) => one.part === "finished");
  assert.ok(part?.part === "finished");
  return part;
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
    ["finished", "closed", "closed-pr"],
  ]);
});

test("a group without a row is left out", () => {
  assert.deepStrictEqual(parts({}), []);
  assert.deepStrictEqual(outline(parts({ items: [item("wait", "waiting")] })), [
    ["waiting", "wait"],
  ]);
});

test("the pull requests stand in merge order, and the finished ones in the finished end", () => {
  const items = [
    item("second", "pr", { order: 2, prState: "open" }),
    item("merged", "pr", { order: 0, prState: "merged" }),
    item("first", "pr", { order: 1, prState: "draft" }),
  ];
  assert.deepStrictEqual(outline(parts({ items })), [
    ["prs", "first", "second"],
    ["finished", "merged"],
  ]);
});

test("an answered item leaves what needs the user for the finished end, a report for its own section", () => {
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
  assert.deepStrictEqual(found[1], [
    "finished",
    "replied",
    "answered",
    "ticked",
  ]);
  assert.strictEqual(found.length, 2);
});

/* Each section of the finished end as its key, the ids it shows and how many more it has. */
const sectionsOf = (found: Part<StoredItem, string, string>[]) =>
  finishedOf(found).sections.map(({ key, items, more }) => [
    key,
    items.map(({ id }) => id),
    more,
  ]);

test("the finished end has the read reports, then the other finished items, then the pull requests", () => {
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
  const found = parts({ items });
  assert.deepStrictEqual(sectionsOf(found), [
    ["read-reports", ["read-last", "dropped", "read-first"], 0],
    ["finished-items", ["ticked"], 0],
    ["finished-prs", ["merged"], 0],
  ]);
  assert.strictEqual(finishedOf(found).count, 5);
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
    ["finished", "sent"],
  ]);
  assert.deepStrictEqual(sectionsOf(found), [["read-reports", ["sent"], 0]]);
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

test("the finished end is closed until it is opened", () => {
  const items = [item("closed", "action", { status: "done" })];
  assert.strictEqual(finishedOf(parts({ items })).open, false);
  assert.strictEqual(
    finishedOf(parts({ items, finishedOpen: true })).open,
    true,
  );
});

test("a section of the finished end shows the newest and counts the rest until it is shown whole", () => {
  const items = Array.from({ length: NEWEST + 2 }, (_, index) =>
    item("done-" + index, "action", {
      status: "done",
      resolvedAt: "2026-03-0" + (index + 1) + "T10:00:00Z",
    }),
  );
  const short = finishedOf(parts({ items, finishedOpen: true }));
  assert.strictEqual(short.count, NEWEST + 2);
  assert.strictEqual(short.sections[0].more, 2);
  assert.deepStrictEqual(
    short.sections[0].items.map(({ id }) => id),
    ["done-6", "done-5", "done-4", "done-3", "done-2"],
  );

  const whole = finishedOf(
    parts({ items, finishedOpen: true, whole: ["finished-items"] }),
  );
  assert.strictEqual(whole.sections[0].more, 0);
  assert.strictEqual(whole.sections[0].items.length, NEWEST + 2);
});

test("the read reports show their newest and count the rest by themselves", () => {
  const items = [
    ...Array.from({ length: NEWEST + 2 }, (_, index) =>
      item("read-" + index, "report", {
        status: "done",
        resolvedAt: "2026-03-0" + (index + 1) + "T10:00:00Z",
      }),
    ),
    item("ticked", "action", { status: "done" }),
  ];
  assert.deepStrictEqual(sectionsOf(parts({ items })), [
    ["read-reports", ["read-6", "read-5", "read-4", "read-3", "read-2"], 2],
    ["finished-items", ["ticked"], 0],
  ]);
  const whole = parts({ items, whole: ["read-reports"] });
  assert.strictEqual(finishedOf(whole).sections[0].items.length, NEWEST + 2);
  assert.strictEqual(finishedOf(whole).count, NEWEST + 3);
});

test("a search looks through every group and opens the finished end with all it finds", () => {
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
      ...closed,
    ],
    dialogs: [
      { shown: "a lamp waits", waits: true },
      { shown: "a chair waits", waits: true },
    ],
    search: search("lamp"),
  });
  assert.deepStrictEqual(outline(found)[0], ["needs", "a lamp waits", "near"]);
  const finished = finishedOf(found);
  assert.strictEqual(finished.open, true);
  assert.strictEqual(finished.count, NEWEST + 3);
  assert.deepStrictEqual(
    finished.sections.map(({ key, items, more }) => [key, items.length, more]),
    [
      ["read-reports", 1, 0],
      ["finished-items", NEWEST + 1, 0],
      ["finished-prs", 1, 0],
    ],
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
