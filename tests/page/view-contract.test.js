"use strict";

/* What every view module has to hold to. A module of `views/` is checked against its sample,
   `fixtures/views/<name>.json`: `session` (a polled session with its `items`), `detail` (only for a
   module that fetches one) and `smallest` (a session with as little as the board sends). */

const test = require("node:test");
const assert = require("node:assert");
const fs = require("node:fs");
const path = require("node:path");

const Views = require(path.join(__dirname, "..", "..", "views.js"));

const MODULES = path.join(__dirname, "..", "..", "views");
const SAMPLES = path.join(__dirname, "fixtures", "views");

const BROWSER_GLOBALS = [
  "window",
  "self",
  "document",
  "navigator",
  "location",
  "history",
  "localStorage",
  "sessionStorage",
  "fetch",
  "WebSocket",
  "Element",
  "HTMLElement",
  "Event",
  "matchMedia",
  "getComputedStyle",
  "requestAnimationFrame",
  "setTimeout",
  "setInterval",
];

const FOLDS = [
  ["folds as by default", Views.folds({})],
  ["every fold open", { open: () => true }],
];

function withoutBrowser(run) {
  const held = BROWSER_GLOBALS.map((name) => [
    name,
    Object.getOwnPropertyDescriptor(globalThis, name),
  ]).filter(([, descriptor]) => descriptor);
  held.forEach(([name]) => delete globalThis[name]);
  try {
    return run();
  } finally {
    held.forEach(([name, descriptor]) =>
      Object.defineProperty(globalThis, name, descriptor),
    );
  }
}

/* Stands in for `tools`: any tool can be called, and gives back a record of the call. */
const tools = new Proxy(
  {},
  {
    get:
      (_, tool) =>
      (...args) => ({ tool, args }),
  },
);

function recorded(drawing) {
  return JSON.stringify(drawing, (_, value) => {
    if (typeof value === "function") return "[function]";
    return value === undefined ? "[undefined]" : value;
  });
}

/* The view of a session as the module has it, or null where it draws none. Each row's recorded
   drawing stands under its key. */
function viewOf(module, session, detail, folds, where) {
  return withoutBrowser(() => {
    const summary = module.summary(session);
    if (summary === null) return null;
    const model = module.model(summary, detail, folds);
    const rows = new Map();
    for (const row of model.rows) {
      assert.ok(row.key, `${where}: a row has no key`);
      assert.ok(
        !Object.values(Views.FRAME_KEYS).includes(row.key),
        `${where}: the key '${row.key}' is the frame's`,
      );
      assert.ok(!rows.has(row.key), `${where}: two rows have key '${row.key}'`);
      assert.strictEqual(
        typeof row.rowMark,
        "string",
        `${where}: row '${row.key}' has no rowMark`,
      );
      rows.set(row.key, {
        itemId: row.itemId,
        mark: row.rowMark,
        drawing: recorded(module.draw(row, tools)),
      });
    }
    assert.ok(
      typeof model.empty === "string" && model.empty,
      `${where}: the empty sentence is not set`,
    );
    return { rows };
  });
}

function* leafPaths(value, at = []) {
  if (value === null || typeof value !== "object") {
    yield at;
    return;
  }
  for (const [name, inner] of Object.entries(value)) {
    yield* leafPaths(inner, [...at, name]);
  }
}

function otherValue(value) {
  if (typeof value === "number") return value + 1;
  if (typeof value === "boolean") return !value;
  return value === null ? "~" : value + "~";
}

function withLeafChanged(input, at) {
  const copy = structuredClone(input);
  const holder = at.slice(0, -1).reduce((value, name) => value[name], copy);
  holder[at.at(-1)] = otherValue(holder[at.at(-1)]);
  return copy;
}

/* The page leaves the items of a module's `itemKind` out of its own lists, so a row may stand for
   an item of that kind only, or the item would be listed twice. */
function checkItemRows(name, module, session, rows) {
  const items = session.items ?? [];
  for (const [key, { itemId }] of rows) {
    if (itemId === undefined) continue;
    const item = items.find((candidate) => candidate.id === itemId);
    assert.ok(item, `${name}: the item of row '${key}' is not in the sample`);
    assert.strictEqual(
      item.kind,
      module.itemKind,
      `${name}: row '${key}' is an item of a kind the module does not declare`,
    );
  }
}

function checkViewContract(name, module, sample) {
  assert.strictEqual(module.name, name, "the module is not named as its file");
  assert.ok(sample, `${name} has no sample`);
  assert.ok(sample.session && sample.smallest, `${name}: incomplete sample`);
  assert.strictEqual(
    "detail" in sample,
    !!module.detail,
    `${name}: the sample has a detail exactly when the module has one`,
  );
  const input = { session: sample.session, detail: sample.detail ?? null };

  for (const [folding, folds] of FOLDS) {
    viewOf(module, sample.smallest, null, folds, `smallest, ${folding}`);
    viewOf(module, sample.session, null, folds, `without detail, ${folding}`);
    const before = viewOf(module, input.session, input.detail, folds, folding);
    assert.ok(before && before.rows.size, `${name}: the sample draws no rows`);
    checkItemRows(name, module, input.session, before.rows);

    for (const at of leafPaths(input)) {
      const changed = withLeafChanged(input, at);
      const where = `${at.join(".")} changed, ${folding}`;
      const after = viewOf(
        module,
        changed.session,
        changed.detail,
        folds,
        where,
      );
      for (const [key, row] of after ? after.rows : []) {
        const old = before.rows.get(key);
        if (!old) continue;
        assert.strictEqual(
          row.mark !== old.mark,
          row.drawing !== old.drawing,
          `${where}: the rowMark of '${key}' and its drawing do not change together`,
        );
      }
    }
  }
}

const moduleFiles = fs.existsSync(MODULES) ? fs.readdirSync(MODULES) : [];

for (const file of moduleFiles) {
  test(`views/${file} holds to the view contract`, () => {
    const name = path.basename(file, ".js");
    const samplePath = path.join(SAMPLES, `${name}.json`);
    const sample = fs.existsSync(samplePath)
      ? JSON.parse(fs.readFileSync(samplePath, "utf8"))
      : undefined;

    checkViewContract(name, require(path.join(MODULES, file)), sample);
  });
}

/* A made-up module and its sample, which hold to the contract, and ways to break it. */

function madeUpRows(summary) {
  return summary.entries.map((entry) => {
    const row = { key: entry.id, label: entry.label, state: entry.state };
    return { ...row, rowMark: Views.rowMark(row) };
  });
}

const good = {
  name: "made-up",
  summary: (session) =>
    Array.isArray(session.entries) ? { entries: session.entries } : null,
  model: (summary) => ({
    title: "Made up",
    count: summary.entries.length,
    empty: "Nothing made up yet",
    rows: madeUpRows(summary),
  }),
  draw: (row, tools) => tools.element("li", { class: row.state }, row.label),
};

const goodSample = {
  session: {
    entries: [
      { id: "a", label: "First", state: "queued", unread: 1 },
      { id: "b", label: "Second", state: "succeeded", unread: 2 },
    ],
  },
  smallest: { entries: [] },
};

function modelWith(change) {
  return (summary) => change(good.model(summary));
}

const rowsOfItems = modelWith((model) => ({
  ...model,
  rows: model.rows.map((row) => ({ ...row, itemId: row.key })),
}));

const itemSample = {
  ...goodSample,
  session: {
    ...goodSample.session,
    items: goodSample.session.entries.map(({ id }) => ({ id, kind: "entry" })),
  },
};

test("a module that holds to the contract passes", () => {
  checkViewContract("made-up", good, goodSample);
});

const BROKEN = [
  ["is not named as its file", { name: "other" }, /not named as its file/],
  [
    "repeats a key",
    {
      model: modelWith((model) => ({
        ...model,
        rows: model.rows.concat(model.rows),
      })),
    },
    /two rows have key 'a'/,
  ],
  [
    "uses a key of the frame",
    {
      model: modelWith((model) => ({
        ...model,
        rows: [{ ...model.rows[0], key: Views.FRAME_KEYS.head }],
      })),
    },
    /the key 'section' is the frame's/,
    { ...goodSample, smallest: goodSample.session },
  ],
  [
    "cannot sum up the smallest session",
    { summary: (session) => ({ entries: session.entries.slice(0, 2) }) },
    /reading 'slice'/,
    { ...goodSample, smallest: {} },
  ],
  [
    "cannot model the smallest session",
    {
      model: (summary) => ({
        ...good.model(summary),
        title: summary.entries[0].label,
      }),
    },
    /reading 'label'/,
  ],
  [
    "sets no empty sentence",
    { model: modelWith((model) => ({ ...model, empty: "" })) },
    /empty sentence is not set/,
  ],
  [
    "draws with a browser global",
    { draw: (row) => document.createElement(row.label) },
    /document is not defined/,
  ],
  [
    "marks what it does not draw",
    {
      model: (summary) => ({
        ...good.model(summary),
        rows: summary.entries.map((entry) => {
          const row = { key: entry.id, label: entry.label, ...entry };
          return { ...row, rowMark: Views.rowMark(row) };
        }),
      }),
    },
    /session\.entries\.0\.unread changed.*do not change together/,
  ],
  [
    "has item rows and declares no kind",
    { model: rowsOfItems },
    /row 'a' is an item of a kind the module does not declare/,
    itemSample,
  ],
  [
    "has item rows of another kind",
    { itemKind: "other", model: rowsOfItems },
    /row 'a' is an item of a kind the module does not declare/,
    itemSample,
  ],
  [
    "has an item row for no item of the sample",
    { itemKind: "entry", model: rowsOfItems },
    /the item of row 'a' is not in the sample/,
  ],
  [
    "draws what it does not mark",
    {
      model: modelWith((model) => ({
        ...model,
        rows: model.rows.map((row) => ({ ...row, rowMark: row.key })),
      })),
    },
    /do not change together/,
  ],
];

for (const [flaw, broken, failure, sample = goodSample] of BROKEN) {
  test(`a module that ${flaw} fails`, () => {
    const module = { ...good, ...broken };

    assert.throws(() => checkViewContract("made-up", module, sample), failure);
  });
}

test("a module with item rows of the kind it declares passes", () => {
  const module = { ...good, itemKind: "entry", model: rowsOfItems };

  checkViewContract("made-up", module, itemSample);
});

test("a module without a sample fails", () => {
  assert.throws(
    () => checkViewContract("made-up", good, undefined),
    /made-up has no sample/,
  );
});

test("a module whose sample draws no rows fails", () => {
  const sample = { ...goodSample, session: goodSample.smallest };

  assert.throws(
    () => checkViewContract("made-up", good, sample),
    /draws no rows/,
  );
});

test("the browser globals are back after a check", () => {
  checkViewContract("made-up", good, goodSample);

  assert.strictEqual(typeof setTimeout, "function");
});

module.exports = { checkViewContract };
