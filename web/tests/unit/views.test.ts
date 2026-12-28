import assert from "node:assert";
import type { VNode } from "preact";
import { test } from "vitest";

import {
  register,
  registered,
  compose,
  labels,
  itemKinds,
  framed,
  canBeSearched,
  rowMark,
  folds,
  readFolds,
  foldsText,
  chosenFolds,
  toggled,
  mergedFolds,
} from "../../src/views.ts";
import type {
  EmptyRow,
  Folds,
  FoldMemory,
  Frame,
  Shown,
  ViewModel,
  ViewModule,
  ViewRow,
  ViewSession,
} from "../../src/views.ts";

/* What a module in plain JavaScript or a stored board may hold, though the types rule it out. */
function malformed<Type>(value: unknown): Type {
  return value as Type;
}

/* These views are never drawn. */
const notDrawn = () => malformed<VNode>(null);

function view(name: string, more: Partial<ViewModule> = {}): ViewModule {
  return {
    name,
    summary: () => null,
    model: () => malformed({ rows: [] }),
    draw: notDrawn,
    ...more,
  };
}

const names = (views: ViewModule[]) => views.map((module) => module.name);

test("a registered module is listed, and the list is a copy", () => {
  const module = view("listed");

  register(module);
  registered().length = 0;

  assert.ok(registered().includes(module));
});

test("a second module of one name is refused", () => {
  register(view("twice"));

  assert.throws(() => register(view("twice")), /two view modules.*'twice'/);
  assert.strictEqual(
    registered().filter((module) => module.name === "twice").length,
    1,
  );
});

test("a module without a required member is refused, naming the member", () => {
  for (const member of ["name", "summary", "model", "draw"] as const) {
    const module: Partial<ViewModule> = view(`lacks-${member}`);
    delete module[member];

    assert.throws(
      () => register(malformed(module)),
      new RegExp(`'${member}'`),
      member,
    );
    assert.ok(!registered().includes(malformed(module)), member);
  }
  assert.throws(() => register(view("")), /'name'/);
  assert.throws(
    () => register(view("no-function", { draw: malformed("li") })),
    /function 'draw'/,
  );
});

test("the modules of a session come in the order it names them", () => {
  const all = [view("first"), view("second"), view("third")];

  assert.deepStrictEqual(names(compose({ views: ["third", "first"] }, all)), [
    "third",
    "first",
  ]);
});

test("the declared views add their labels to the title", () => {
  const all = [view("plain"), view("hub", { label: "Hub" })];

  assert.deepStrictEqual(
    labels({ declaredViews: ["newer", "plain", "hub"] }, all),
    ["Hub"],
  );
  assert.deepStrictEqual(labels({ views: ["hub"] }, all), []);
});

test("the kinds of the items that views own are those their modules name", () => {
  const all = [
    view("plain"),
    view("hub", { itemKind: "deploy" }),
    view("reviews", { itemKind: "review" }),
  ];

  assert.deepStrictEqual(itemKinds(all), ["deploy", "review"]);
  assert.deepStrictEqual(itemKinds([view("plain")]), []);
});

test("a name without a module is ignored", () => {
  const all = [view("known")];

  assert.deepStrictEqual(names(compose({ views: ["newer", "known"] }, all)), [
    "known",
  ]);
});

test("a session without views has no modules", () => {
  for (const session of [null, {}, { views: [] }, { views: "known" }]) {
    assert.deepStrictEqual(compose(malformed(session), [view("known")]), []);
  }
});

test("a row's mark is of all its fields but the mark and the default of its fold", () => {
  const row = { key: "a", title: "A", runs: [{ state: "queued" }] };
  const mark = rowMark(row);

  assert.strictEqual(rowMark({ ...row, rowMark: mark }), mark);
  assert.strictEqual(rowMark({ ...row, defaultOpen: true }), mark);
  assert.notStrictEqual(rowMark({ ...row, title: "B" }), mark);
  assert.notStrictEqual(
    rowMark({ ...row, runs: [{ state: "running" }] }),
    mark,
  );
});

test("a fold is as chosen, else as it is by default", () => {
  const chosen = folds({ opened: true, closed: false });

  assert.strictEqual(chosen.open("opened", false), true);
  assert.strictEqual(chosen.open("closed", true), false);
  assert.strictEqual(chosen.open("untouched", true), true);
  assert.strictEqual(chosen.open("untouched", false), false);
});

test("only what differs from the default is remembered", () => {
  const opened = toggled([], "scope", "section", false);
  assert.deepStrictEqual(chosenFolds(opened, "scope"), { section: true });
  assert.deepStrictEqual(chosenFolds(opened, "other"), {});
  assert.deepStrictEqual(toggled(opened, "scope", "section", false), []);

  const folded = toggled([], "scope", "phase/1", true);
  assert.deepStrictEqual(chosenFolds(folded, "scope"), { "phase/1": false });
  assert.deepStrictEqual(toggled(folded, "scope", "phase/1", true), []);
});

test("a fold that keeps its choice is remembered open and closed, whatever its default", () => {
  for (const byDefault of [true, false]) {
    const once = toggled([], "scope", "section", byDefault, true);
    const twice = toggled(once, "scope", "section", byDefault, true);

    assert.deepStrictEqual(chosenFolds(once, "scope"), { section: !byDefault });
    assert.deepStrictEqual(chosenFolds(twice, "scope"), { section: byDefault });
    assert.deepStrictEqual(readFolds(foldsText(twice)), twice);
  }
});

test("the 50 scopes used last are remembered", () => {
  let memory: FoldMemory = [];
  for (let n = 1; n <= 50; n++) {
    memory = toggled(memory, `s${n}`, "section", false);
  }
  memory = toggled(memory, "s1", "completed", false);
  memory = toggled(memory, "s51", "section", false);
  assert.strictEqual(memory.length, 50);
  assert.deepStrictEqual(chosenFolds(memory, "s2"), {});
  assert.deepStrictEqual(chosenFolds(memory, "s1"), {
    section: true,
    completed: true,
  });
  assert.deepStrictEqual(readFolds(foldsText(memory)), memory);
});

test("folds another tab stored for other scopes are kept", () => {
  const stored: FoldMemory = [
    ["theirs", { section: true }],
    ["ours", { old: true }],
  ];
  const memory: FoldMemory = [
    ["theirs", { stale: true }],
    ["ours", { section: true }],
  ];

  assert.deepStrictEqual(mergedFolds(stored, memory, "ours"), [
    ["theirs", { section: true }],
    ["ours", { section: true }],
  ]);
  assert.deepStrictEqual(mergedFolds(stored, [], "ours"), [
    ["theirs", { section: true }],
  ]);
});

/* The frame reads no mark of the rows a module gives it. */
const unmarked = (rows: object[]) => rows as ViewRow[];

type Words = ViewSession & { words?: string[] };

/* A view that lists the session's words, one row each, below a row that folds them. */
const listing = view("listing", {
  summary: (session: Words) => session.words || null,
  model: (words: string[], detail: unknown, unfolded: Folds) => {
    const open = unfolded.open("group", false);
    return {
      title: "Words",
      count: words.length,
      empty: "No words",
      rows: words.length
        ? unmarked([
            { key: "group", foldable: true, open, defaultOpen: false },
          ]).concat(
            unmarked(
              open ? words.map((word) => ({ key: `word/${word}`, word })) : [],
            ),
          )
        : [],
    };
  },
  search: (row: ViewRow & { word?: string }, terms) =>
    terms.every((term) => (row.word || "").includes(term)),
});

function frameOf(
  module: ViewModule,
  more: Partial<Shown> & { session?: Words } = {},
): Frame | null {
  return framed(module, {
    session: { id: "sid", words: ["one", "two"] } as Words,
    detail: null,
    memory: [],
    terms: [],
    ...more,
  });
}

const rowKeys = (frame: Frame | null) => frame!.rows.map((row) => row.key);

test("a view's head is the first row of its frame", () => {
  const frame = frameOf(listing)!;

  assert.deepStrictEqual(rowKeys(frame), ["section", "group"]);
  assert.strictEqual(frame.rows[0].title, "Words");
  assert.strictEqual(frame.rows[0].count, 2);
  assert.strictEqual(frame.rows[0].open, true);
  assert.strictEqual(typeof frame.rows[0].rowMark, "string");
});

test("a view's head has a kind and a progress only where the model gives them", () => {
  const headOf = (more: Partial<ViewModel>) =>
    frameOf({
      ...listing,
      model: (...args) => ({ ...listing.model(...args), ...more }),
    })!.rows[0];

  const neither = headOf({ count: "1 of 2 read" });
  assert.strictEqual(neither.kind, null);
  assert.strictEqual(neither.progress, null);
  const both = headOf({
    kind: "Reading list",
    progress: { done: 1, total: 2 },
  });
  assert.strictEqual(both.kind, "Reading list");
  assert.deepStrictEqual(both.progress, { done: 1, total: 2 });
  assert.notStrictEqual(both.rowMark, headOf({ kind: "Reading list" }).rowMark);
  assert.strictEqual(
    headOf({ progress: { done: 0, total: 0 } }).progress,
    null,
  );
});

test("a view can be searched while it has rows, folded or not", () => {
  const session: Words = { id: "sid", words: ["one"] };

  assert.strictEqual(
    canBeSearched({ ...listing, startsFolded: true }, session, null),
    true,
  );
  assert.strictEqual(
    canBeSearched(listing, { ...session, words: [] } as Words, null),
    false,
  );
  assert.strictEqual(canBeSearched(listing, { id: "sid" }, null), false);
  assert.strictEqual(
    canBeSearched({ ...listing, search: undefined }, session, null),
    false,
  );
});

test("a view that does not know what the session holds has no frame", () => {
  assert.strictEqual(frameOf(listing, { session: { id: "sid" } }), null);
});

test("a view that starts folded shows its head alone until it is opened", () => {
  const folded = { ...listing, startsFolded: true };

  assert.deepStrictEqual(rowKeys(frameOf(folded)), ["section"]);
  const memory = toggled([], "sid", "section", false);
  assert.deepStrictEqual(rowKeys(frameOf(folded, { memory })), [
    "section",
    "group",
  ]);
});

test("a view that does not start folded cannot be folded as a whole, whatever is remembered", () => {
  const memory: FoldMemory = [["sid", { section: false }]];
  const [head, ...rows] = frameOf(listing, { memory })!.rows;

  assert.strictEqual(head.foldable, false);
  assert.strictEqual(head.open, true);
  assert.strictEqual(rows.length, 1);
  assert.strictEqual(
    frameOf({ ...listing, startsFolded: true })!.rows[0].foldable,
    true,
  );
});

test("a view that is a place of its own starts as it is told, and the user's choice wins", () => {
  const folded = { ...listing, startsFolded: true };
  const headOf = (more: Partial<Shown>) => frameOf(folded, more)!.rows[0];

  assert.strictEqual(headOf({ startsOpen: true }).open, true);
  assert.strictEqual(headOf({ startsOpen: false }).open, false);
  for (const startsOpen of [true, false])
    for (const section of [true, false]) {
      const memory: FoldMemory = [["sid", { section }]];
      assert.strictEqual(headOf({ startsOpen, memory }).open, section);
    }
});

test("only the head of a view that is a place of its own keeps every choice", () => {
  const folded = { ...listing, startsFolded: true };
  const plain = frameOf(folded)!.rows[0];
  const place = frameOf(folded, { startsOpen: false })!.rows[0];

  assert.strictEqual(plain.keepsChoice, false);
  assert.strictEqual(place.keepsChoice, true);
  assert.strictEqual(place.rowMark, plain.rowMark);
});

test("folds are remembered under the view's scope, else the session", () => {
  const scoped: ViewModule = {
    ...listing,
    foldScope: (words: string[]) => words[0],
  };
  const memory = toggled([], "one", "group", false);

  assert.strictEqual(frameOf(listing)!.scope, "sid");
  assert.strictEqual(frameOf(listing, { memory })!.rows.length, 2);
  assert.strictEqual(frameOf(scoped, { memory })!.scope, "one");
  assert.strictEqual(frameOf(scoped, { memory })!.rows.length, 4);
});

test("an open view without rows says so, unless a warning says why", () => {
  const session = { id: "sid", words: [] };
  const warned: ViewModule = {
    ...listing,
    model: (...args) => ({
      ...listing.model(...args),
      notes: ["plain", { text: "Gone.", tone: "warn" }],
    }),
  };

  const empty = frameOf(listing, { session })!.rows[1] as EmptyRow;
  assert.strictEqual(empty.text, "No words");
  const frame = frameOf(warned, { session })!;
  assert.strictEqual(frame.rows.length, 1);
  assert.deepStrictEqual(frame.rows[0].notes, [
    { text: "plain", tone: null, since: null },
    { text: "Gone.", tone: "warn", since: null },
  ]);
});

test("a search opens every fold and shows the rows it finds", () => {
  const memory = toggled([], "sid", "section", true);
  const terms = ["tw"];

  assert.deepStrictEqual(rowKeys(frameOf(listing, { memory, terms })), [
    "section",
    "word/two",
  ]);
  assert.strictEqual(frameOf(listing, { terms: ["three"] }), null);
});

test("a view without a search is hidden during one", () => {
  const { search, ...plain } = listing;

  assert.strictEqual(frameOf(plain, { terms: ["one"] }), null);
});

test("a stored value of an unknown shape is as none", () => {
  for (const stored of [
    null,
    "",
    "{",
    '"text"',
    "{}",
    "[1]",
    '[["scope"]]',
    '[["scope",{"section":"yes"}]]',
    '[[1,{"section":true}]]',
  ]) {
    assert.deepStrictEqual(readFolds(stored), [], String(stored));
  }
});
