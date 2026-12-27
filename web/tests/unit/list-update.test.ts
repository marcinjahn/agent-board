import assert from "node:assert";
import { test } from "vitest";

import {
  steps,
  rowMark,
  rowsInArea,
  lookedAt,
  correction,
  restAfter,
} from "../../src/rules/list-update.ts";
import type {
  PlacedRow,
  Row,
  RowSource,
  Step,
} from "../../src/rules/list-update.ts";

/* "a b:2" is the row `a` with the mark "1" and the row `b` with the mark "2". */
function list(text: string): Row[] {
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
function apply(before: Row[], wanted: Row[], todo: Step[]) {
  const rows: { key: string; mark: string | undefined }[] = before.map(
    (row) => ({ ...row }),
  );
  const marks = new Map(wanted.map((row) => [row.key, row.mark]));
  const place = (key: string) => {
    const at = rows.findIndex((row) => row.key === key);
    assert.ok(at >= 0, `no row ${key}`);
    return at;
  };
  const putBefore = (row: (typeof rows)[number], key: string | null) => {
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

function keysOf(todo: Step[], type: Step["type"]) {
  return todo
    .filter((step) => step.type === type)
    .map((step) => step.key)
    .sort();
}

function check(before: Row[], wanted: Row[]) {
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
function generator(seed: number) {
  let state = seed;
  return (below: number) => {
    state = (state + 0x6d2b79f5) | 0;
    let value = Math.imul(state ^ (state >>> 15), 1 | state);
    value = (value + Math.imul(value ^ (value >>> 7), 61 | value)) ^ value;
    return ((value ^ (value >>> 14)) >>> 0) % below;
  };
}

function randomList(random: (below: number) => number): Row[] {
  const keys = "abcdefghij".split("");
  const length = random(keys.length + 1);
  return Array.from({ length }, () => ({
    key: keys.splice(random(keys.length), 1)[0],
    mark: String(random(3)),
  }));
}

/* Tries every subsequence. */
function longestIncreasingLength(values: number[]) {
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
        .filter((row) => old.get(row.key)!.mark !== row.mark)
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
          longestIncreasingLength(kept.map((row) => old.get(row.key)!.place)),
      about,
    );
  }
});

function item(overrides?: object) {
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

function mark(overrides?: object, row?: Partial<RowSource>) {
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
    "createdAt",
    "updatedAt",
    "order",
    "pending",
    "typed",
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

const AREA = { top: 50, bottom: 450 };

/* Rows of 100 px from `top` down, one for each key. */
function placed(keys: string, top: number): PlacedRow[] {
  return keys.split(" ").map((key, index) => ({
    key,
    top: top + index * 100,
    bottom: top + (index + 1) * 100,
  }));
}

function keysInArea(rows: PlacedRow[], most = Infinity) {
  return rowsInArea(rows, (row) => row, AREA, most).map(({ key }) => key);
}

test("the rows in the area are those with any part inside it, from top to bottom", () => {
  assert.deepStrictEqual(keysInArea(placed("a b c d e f", -60)), [
    "b",
    "c",
    "d",
    "e",
    "f",
  ]);
  assert.deepStrictEqual(keysInArea(placed("a b c d e f", -50)), [
    "b",
    "c",
    "d",
    "e",
  ]);
  assert.deepStrictEqual(keysInArea(placed("a b c", -60), 1), ["b"]);
  assert.deepStrictEqual(keysInArea(placed("a", -50)), []);
  assert.deepStrictEqual(keysInArea(placed("a", 450)), []);
  assert.deepStrictEqual(keysInArea([]), []);
});

test("the first row in the area of a long list is found by measuring few of its rows", () => {
  const rows = placed(
    Array.from({ length: 1000 }, (_, index) => "r" + index).join(" "),
    -50000,
  );
  let measured = 0;
  const found = rowsInArea(
    rows,
    (row) => {
      measured++;
      return row;
    },
    AREA,
    1,
  );
  assert.deepStrictEqual(
    found.map(({ key }) => key),
    ["r500"],
  );
  assert.ok(measured <= 12, `${measured} rows were measured`);
});

function lookedAtAfter(rows: PlacedRow[], before: string, wanted: string) {
  return lookedAt(rows, AREA, steps(list(before), list(wanted)));
}

test("the first row on screen is looked at when it is kept", () => {
  assert.strictEqual(lookedAt(placed("a b c", 60), AREA, []), "a");
  assert.strictEqual(
    lookedAtAfter(placed("a b c", 60), "x a b c", "y a b:2 c"),
    "a",
  );
});

test("a kept row is looked at also when only its lower part is on screen", () => {
  assert.strictEqual(lookedAt(placed("a b c", 0), AREA, []), "a");
  assert.strictEqual(
    lookedAtAfter(placed("a b c", 0), "a b c", "a b:2 c"),
    "a",
  );
});

test("a replaced row is looked at when its top is on screen", () => {
  const change = ["a b c", "a:2 b c"] as const;
  assert.strictEqual(lookedAtAfter(placed("a b c", 60), ...change), "a");
  assert.strictEqual(lookedAtAfter(placed("a b c", 50), ...change), "a");
});

test("a replaced row partly on screen is looked at only when no other row will do", () => {
  const rows = placed("a b c", 0);
  assert.strictEqual(lookedAtAfter(rows, "a b c", "a:2 b c"), "b");
  assert.strictEqual(lookedAtAfter(rows, "a b c", "a:2 b:2 c"), "b");
  assert.strictEqual(lookedAtAfter(rows, "a b c", "a:2"), "a");
});

test("a moved or removed row is not looked at", () => {
  const rows = placed("a b c", 60);
  assert.strictEqual(lookedAtAfter(rows, "a b c", "b c a"), "b");
  assert.strictEqual(lookedAtAfter(rows, "a b c", "b c a:2"), "b");
  assert.strictEqual(lookedAtAfter(rows, "a b c", "b c"), "b");
});

test("a row that went from one list to another is not looked at", () => {
  const applied = [
    ...steps(list("a b"), list("b")),
    ...steps(list("c"), list("a c")),
  ];
  assert.strictEqual(lookedAt(placed("a b c", 60), AREA, applied), "b");
});

test("a view that comes or goes above the items leaves the item on screen in its place", () => {
  /* The views' column stands above the items' and ends above the area. */
  const before = placed("v1 v2 i1 i2", -160);
  const views = list("v1 v2");
  for (const [wanted, height] of [
    ["v1 new v2", 100],
    ["v2", -100],
  ] as const) {
    const applied = [
      ...steps(views, list(wanted)),
      ...steps(list("i1 i2"), list("i1 i2")),
    ];
    const key = lookedAt(before, AREA, applied);
    assert.strictEqual(key, "i1", wanted);
    const { top } = before.find((row) => row.key === key)!;
    assert.strictEqual(
      correction({ before: top, after: top + height, scroll: 500, rest: 0 })
        .distance,
      height,
    );
  }
});

test("a view that goes while it is partly on screen leaves the item below it in its place", () => {
  const applied = steps(list("v1 v2"), list("v1"));
  assert.strictEqual(
    lookedAt(placed("v1 v2 i1 i2", -140), AREA, applied),
    "i1",
  );
});

test("a row with no part inside the area is not looked at", () => {
  assert.strictEqual(lookedAt(placed("a b c", -60), AREA, []), "b");
  assert.strictEqual(lookedAt(placed("a b", -50), AREA, []), "b");
  assert.strictEqual(lookedAt(placed("a", -50), AREA, []), null);
  assert.strictEqual(lookedAt(placed("a", 450), AREA, []), null);
});

test("without a row left there is none to look at", () => {
  assert.strictEqual(lookedAt([], AREA, []), null);
  assert.strictEqual(lookedAtAfter(placed("a b", 60), "a b", "c"), null);
});

test("the correction is the distance the row went", () => {
  const change = { before: 100, scroll: 2000, rest: 0 };
  assert.deepStrictEqual(correction({ ...change, after: 228 }), {
    distance: 128,
    rest: 0,
  });
  assert.deepStrictEqual(correction({ ...change, after: -28 }), {
    distance: -128,
    rest: 0,
  });
  assert.deepStrictEqual(correction({ ...change, after: 100 }), {
    distance: 0,
    rest: 0,
  });
});

test("nothing is corrected at the very top", () => {
  for (const scroll of [0, -20])
    assert.deepStrictEqual(
      correction({ before: 100, after: 228, scroll, rest: 0.25 }),
      { distance: 0, rest: 0 },
    );
});

test("under half a pixel nothing is scrolled and the distance is carried", () => {
  const first = correction({ before: 100, after: 99.75, scroll: 9, rest: 0 });
  assert.deepStrictEqual(first, { distance: 0, rest: -0.25 });
  assert.deepStrictEqual(
    correction({ before: 99.75, after: 99.5, scroll: 9, rest: first.rest }),
    { distance: -0.5, rest: 0 },
  );
});

test("what rounding leaves of a correction is carried, a pixel or more is not", () => {
  assert.strictEqual(restAfter(128, 128), 0);
  assert.strictEqual(restAfter(128.25, 128), 0.25);
  assert.strictEqual(restAfter(-0.75, -1), 0.25);
  assert.strictEqual(restAfter(128, 127), 0);
  assert.strictEqual(restAfter(-128, -40), 0);
});

/* A page that keeps its scroll position in whole pixels and within its ends, with one row looked
   at. `anchored` stands for a browser that makes up for a change by itself. */
function simulatedPage({
  rowAt,
  scroll,
  end,
  anchored,
}: {
  rowAt: number;
  scroll: number;
  end: number;
  anchored?: boolean;
}) {
  let rest = 0;
  const top = () => rowAt - scroll;
  const scrollBy = (distance: number) => {
    const from = scroll;
    scroll = Math.min(end, Math.max(0, Math.round(scroll + distance)));
    return scroll - from;
  };
  return {
    top,
    scroll: () => scroll,
    /* The content above the row grows by `height`. */
    update(height: number) {
      const before = top();
      const start = scroll;
      rowAt += height;
      if (anchored) scrollBy(height);
      const change = correction({ before, after: top(), scroll: start, rest });
      rest = change.distance
        ? restAfter(change.distance, scrollBy(change.distance))
        : change.rest;
    },
  };
}

test("many updates with fractional heights leave the row within a pixel of its start", () => {
  const rounds: ((round: number) => number)[] = [
    () => 0.3,
    () => -0.3,
    () => 117.3,
    (round) => (round % 2 ? 117.75 : -118.2),
    (round) => 117.3 + (round % 3) * 0.45,
  ];
  for (const anchored of [false, true])
    for (const height of rounds) {
      const page = simulatedPage({
        rowAt: 50300.4,
        scroll: 50000,
        end: 100000,
        anchored,
      });
      const start = page.top();
      for (let round = 0; round < 200; round++) {
        page.update(height(round));
        assert.ok(Math.abs(page.top() - start) < 1, `${height} ${round}`);
      }
    }
});

test("what the page's end or top cut off is not paid back by the next update", () => {
  const atEnd = simulatedPage({ rowAt: 1200, scroll: 990, end: 1000 });
  atEnd.update(100);
  assert.strictEqual(atEnd.scroll(), 1000);
  atEnd.update(-5);
  assert.strictEqual(atEnd.scroll(), 995);

  const atTop = simulatedPage({ rowAt: 300, scroll: 40, end: 1000 });
  atTop.update(-100);
  assert.strictEqual(atTop.scroll(), 0);
  atTop.update(100);
  assert.strictEqual(atTop.scroll(), 0);
});

test("a mirrored row is inserted, replaced and removed beside stored ones by its key", () => {
  const item = { id: "dialog:1000-1", kind: "plan", openable: true };
  const mirrored = (over?: object) => ({
    key: "sid/" + item.id,
    mark: rowMark({ item: { ...item, ...over }, delivery: null }),
  });
  const stored = { key: "sid/dialog", mark: "1" };
  const open = [mirrored(), stored];
  const ended = [
    mirrored({ openable: false, ended: { how: "approved" } }),
    stored,
  ];

  assert.deepStrictEqual(steps([stored], open), [
    { type: "insert", key: "sid/dialog:1000-1", before: "sid/dialog" },
  ]);
  assert.deepStrictEqual(steps(open, [mirrored(), stored]), []);
  assert.deepStrictEqual(steps(open, ended), [
    { type: "replace", key: "sid/dialog:1000-1" },
  ]);
  assert.deepStrictEqual(steps(ended, [stored]), [
    { type: "remove", key: "sid/dialog:1000-1" },
  ]);
  assert.notStrictEqual(mirrored().mark, mirrored({ openable: false }).mark);
});
