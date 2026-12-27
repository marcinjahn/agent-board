import assert from "node:assert";
import { describe, expect, test } from "vitest";

import {
  openRowsOf,
  rowsOf,
  stepsBetween,
} from "../../src/rules/list-outline.ts";
import type { Outline } from "../../src/rules/list-outline.ts";

const row = (key: string, mark = "1"): Outline => ({ key, mark, isRow: true });
const part = (key: string, ...children: Outline[]): Outline => ({
  key,
  mark: "1",
  children,
});

test("the rows of a column come from top to bottom, however deep they stand", () => {
  const outline = [
    part("view", row("head"), part("list", row("a"), row("b"))),
    { key: "search", mark: "1" },
    part("queue", row("c")),
  ];
  assert.deepStrictEqual(
    rowsOf(outline).map(({ key }) => key),
    ["head", "a", "b", "c"],
  );
});

test("a closed part or group has no open rows", () => {
  const closed = (key: string, ...children: Outline[]): Outline => ({
    ...part(key, ...children),
    folded: true,
  });
  const outline = [
    part("view", row("head"), closed("group", row("a"))),
    closed("finished", part("list", row("b"))),
    part("queue", row("c")),
  ];
  assert.deepStrictEqual(
    openRowsOf(outline).map(({ key }) => key),
    ["head", "c"],
  );
});

describe("the steps between two outlines", () => {
  test("are none where nothing changed", () => {
    const outline = [part("queue", row("a"), row("b"))];
    assert.deepStrictEqual(stepsBetween(outline, outline), []);
  });

  test("name a row that goes from a part that stays", () => {
    const steps = stepsBetween(
      [part("queue", row("a"), row("b"))],
      [part("queue", row("b"))],
    );
    assert.deepStrictEqual(steps, [{ type: "remove", key: "a" }]);
  });

  test("name every row that goes with its part", () => {
    const steps = stepsBetween(
      [part("queue", row("a"), row("b")), part("done")],
      [part("done")],
    );
    expect(steps).toEqual(
      expect.arrayContaining([
        { type: "remove", key: "queue" },
        { type: "remove", key: "a" },
        { type: "remove", key: "b" },
      ]),
    );
    assert.strictEqual(steps.length, 3);
  });

  test("name every row that comes with its part", () => {
    const steps = stepsBetween([], [part("queue", row("a"))]);
    assert.deepStrictEqual(
      steps.map(({ type, key }) => [type, key]),
      [
        ["insert", "queue"],
        ["insert", "a"],
      ],
    );
  });

  test("name a row that is another one now", () => {
    const steps = stepsBetween(
      [part("queue", row("a", "1"))],
      [part("queue", row("a", "2"))],
    );
    assert.deepStrictEqual(
      steps.map(({ type, key }) => [type, key]),
      [["replace", "a"]],
    );
  });

  test("have a row that changes its part go and come", () => {
    const steps = stepsBetween(
      [part("queue", row("a"), row("b")), part("done")],
      [part("queue", row("b")), part("done", row("a"))],
    );
    assert.deepStrictEqual(steps.map(({ type, key }) => [type, key]).sort(), [
      ["insert", "a"],
      ["remove", "a"],
    ]);
  });
});
