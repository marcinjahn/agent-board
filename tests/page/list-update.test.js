"use strict";

const test = require("node:test");
const assert = require("node:assert");
const path = require("node:path");

const { steps, rowMark } = require(
  path.join(__dirname, "..", "..", "list-update.js"),
);

/* "a b:2" is the row `a` with the mark "1" and the row `b` with the mark "2". */
function list(text) {
  return text
    .split(" ")
    .filter(Boolean)
    .map((word) => {
      const [key, mark = "1"] = word.split(":");
      return { key, mark };
    });
}

/* Applies the steps as a page would to its elements: a row is an object that stays the same one
   unless a step replaces it. */
function apply(before, wanted, todo) {
  const rows = before.map((row) => ({ ...row }));
  const marks = new Map(wanted.map((row) => [row.key, row.mark]));
  const place = (key) => {
    const at = rows.findIndex((row) => row.key === key);
    assert.ok(at >= 0, `no row ${key}`);
    return at;
  };
  const putBefore = (row, key) => {
    rows.splice(key === null ? rows.length : place(key), 0, row);
  };
  for (const step of todo) {
    if (step.type === "remove") {
      rows.splice(place(step.key), 1);
    } else if (step.type === "replace") {
      rows[place(step.key)] = { key: step.key, mark: marks.get(step.key) };
    } else if (step.type === "insert") {
      assert.ok(!rows.some((row) => row.key === step.key));
      putBefore({ key: step.key, mark: marks.get(step.key) }, step.before);
    } else {
      assert.strictEqual(step.type, "move");
      putBefore(rows.splice(place(step.key), 1)[0], step.before);
    }
  }
  return rows;
}

function keysOf(todo, type) {
  return todo
    .filter((step) => step.type === type)
    .map((step) => step.key)
    .sort();
}

function check(before, wanted) {
  const todo = steps(before, wanted);
  assert.deepStrictEqual(apply(before, wanted, todo), wanted);
  return todo;
}

test("equal lists give no steps", () => {
  assert.deepStrictEqual(steps(list("a b c"), list("a b c")), []);
  assert.deepStrictEqual(steps([], []), []);
});

test("rows are gained, lost and changed where they are", () => {
  assert.deepStrictEqual(steps(list("a c"), list("a b c d")), [
    { type: "insert", key: "d", before: null },
    { type: "insert", key: "b", before: "c" },
  ]);
  assert.deepStrictEqual(steps(list("a b c"), list("b")), [
    { type: "remove", key: "a" },
    { type: "remove", key: "c" },
  ]);
  assert.deepStrictEqual(steps(list("a b c"), list("a b:2 c")), [
    { type: "replace", key: "b" },
  ]);
});

test("one row that goes to another place is the only one moved", () => {
  assert.deepStrictEqual(steps(list("a b c d"), list("b c d a")), [
    { type: "move", key: "a", before: null },
  ]);
  assert.deepStrictEqual(steps(list("a b c d"), list("d a b c")), [
    { type: "move", key: "d", before: "a" },
  ]);
});

test("a row that changes its mark and its place is replaced and moved", () => {
  const todo = check(list("a b c"), list("c:2 a b"));
  assert.deepStrictEqual(todo, [
    { type: "replace", key: "c" },
    { type: "move", key: "c", before: "a" },
  ]);
});

test("every kind of change at once", () => {
  const todo = check(list("a b c d e"), list("f e b:2 a g c"));
  assert.deepStrictEqual(keysOf(todo, "remove"), ["d"]);
  assert.deepStrictEqual(keysOf(todo, "insert"), ["f", "g"]);
  assert.deepStrictEqual(keysOf(todo, "replace"), ["b"]);
  assert.strictEqual(keysOf(todo, "move").length, 2);
});

test("an empty list before or after", () => {
  assert.strictEqual(check([], list("a b c")).length, 3);
  assert.strictEqual(check(list("a b c"), []).length, 3);
});

test("keys named like properties of every object are keys like any other", () => {
  check(list("constructor __proto__ a"), list("a toString __proto__"));
});

/* mulberry32 */
function generator(seed) {
  let state = seed;
  return (below) => {
    state = (state + 0x6d2b79f5) | 0;
    let value = Math.imul(state ^ (state >>> 15), 1 | state);
    value = (value + Math.imul(value ^ (value >>> 7), 61 | value)) ^ value;
    return ((value ^ (value >>> 14)) >>> 0) % below;
  };
}

function randomList(random) {
  const keys = "abcdefghij".split("");
  const length = random(keys.length + 1);
  return Array.from({ length }, () => ({
    key: keys.splice(random(keys.length), 1)[0],
    mark: String(random(3)),
  }));
}

/* Tries every subsequence. */
function longestIncreasingLength(values) {
  let longest = 0;
  for (let chosen = 0; chosen < 1 << values.length; chosen++) {
    const picked = values.filter((_, index) => chosen & (1 << index));
    if (picked.every((value, i) => i === 0 || picked[i - 1] < value))
      longest = Math.max(longest, picked.length);
  }
  return longest;
}

test("generated pairs of lists", () => {
  const random = generator(43);
  for (let round = 0; round < 5000; round++) {
    const before = randomList(random);
    const wanted = randomList(random);
    const about = `${JSON.stringify(before)} -> ${JSON.stringify(wanted)}`;
    const old = new Map(
      before.map((row, place) => [row.key, { ...row, place }]),
    );
    const kept = wanted.filter((row) => old.has(row.key));
    const todo = steps(before, wanted);

    assert.deepStrictEqual(apply(before, wanted, todo), wanted, about);
    assert.deepStrictEqual(
      keysOf(todo, "replace"),
      kept
        .filter((row) => old.get(row.key).mark !== row.mark)
        .map((row) => row.key)
        .sort(),
      about,
    );
    assert.strictEqual(
      keysOf(todo, "remove").length,
      before.length - kept.length,
      about,
    );
    assert.strictEqual(
      keysOf(todo, "insert").length,
      wanted.length - kept.length,
      about,
    );
    assert.ok(
      keysOf(todo, "move").length <=
        kept.length -
          longestIncreasingLength(kept.map((row) => old.get(row.key).place)),
      about,
    );
  }
});

function item(overrides) {
  return {
    id: "a",
    kind: "action",
    title: "Update",
    status: "open",
    commands: [{ label: "Host", text: "ls" }],
    user: { done: false, seq: 1, at: "2026-01-01T00:00:00Z" },
    ...overrides,
  };
}

function mark(overrides, row) {
  return rowMark({ item: item(overrides), delivery: null, ...row });
}

test("a row's mark follows everything the row is drawn from", () => {
  const changes = [
    mark({ title: "Other" }),
    mark({ status: "done" }),
    mark({ commands: [{ label: "Host", text: "ls -l" }] }),
    mark({ user: { done: true, seq: 1, at: "2026-01-01T00:00:00Z" } }),
    mark({ resolvedAt: "2026-01-02T00:00:00Z" }),
    mark({ addedLater: 1 }),
    mark({}, { delivery: ["warn", "Claude has not seen it."] }),
    mark({}, { editing: true }),
    mark({}, { ended: true }),
  ];
  assert.strictEqual(new Set([mark(), ...changes]).size, changes.length + 1);
});

test("fields that draw nothing leave the mark as it is", () => {
  for (const field of [
    "seq",
    "requestSeq",
    "requestedAt",
    "updatedAt",
    "order",
    "pending",
    "deliveries",
    "woken",
    "unconfirmed",
    "automatic",
    "prStateRead",
  ])
    assert.strictEqual(mark({ [field]: 7 }), mark(), field);
  assert.strictEqual(
    mark({ user: { done: false, seq: 9, at: "2026-01-01T00:00:00Z" } }),
    mark(),
  );
  assert.notStrictEqual(
    mark({ runs: [{ order: 1 }] }),
    mark({ runs: [{ order: 2 }] }),
  );
});

test("the order of an object's fields does not change the mark", () => {
  assert.strictEqual(
    rowMark({ item: { id: "a", user: { by: "x", done: true } } }),
    rowMark({ item: { user: { done: true, by: "x" }, id: "a" } }),
  );
});

test("while an item is written only the start and the end change its mark", () => {
  const writing = mark({}, { writing: true });
  assert.notStrictEqual(writing, mark());
  assert.strictEqual(
    mark(
      { title: "Other", status: "done", user: null },
      { writing: true, editing: true, ended: true, delivery: ["bad", "No."] },
    ),
    writing,
  );
  assert.notStrictEqual(mark({ user: { done: true, seq: 2 } }), writing);
});

test("an item that is not well formed has a mark", () => {
  for (const stored of [
    {},
    { user: null },
    { user: "done" },
    { user: [1] },
    { toString: "x", toJSON: "y" },
    null,
    "text",
  ])
    assert.strictEqual(typeof rowMark({ item: stored }), "string");
  assert.notStrictEqual(
    rowMark({ item: { user: "a" } }),
    rowMark({ item: { user: "b" } }),
  );
  assert.notStrictEqual(
    rowMark({ item: JSON.parse('{"__proto__": 1}') }),
    rowMark({ item: {} }),
  );
});
