import assert from "node:assert";
import { describe, test } from "vitest";

import { headParts } from "../../src/rules/view-head.ts";
import type { HeadFacts } from "../../src/rules/view-head.ts";

const partsOf = (facts: Partial<HeadFacts>) =>
  headParts({
    title: "Harbour",
    kind: null,
    count: null,
    progress: null,
    ...facts,
  });

test("a kind is the title, and the name, the count in words and the progress are the summary", () => {
  assert.deepStrictEqual(
    partsOf({
      kind: "Voyage",
      count: "3 of 4 legs done",
      progress: { done: 3, total: 4 },
    }),
    {
      title: "Voyage",
      number: null,
      summary: { name: "Harbour", text: "3 of 4 legs done", share: 0.75 },
    },
  );
});

test("a number stands beside the title, with a kind as well", () => {
  assert.deepStrictEqual(partsOf({ count: 7 }), {
    title: "Harbour",
    number: 7,
    summary: null,
  });
  assert.deepStrictEqual(partsOf({ kind: "Voyage", count: 7 }), {
    title: "Voyage",
    number: 7,
    summary: { name: "Harbour", text: null, share: null },
  });
});

test("a count in words is the summary of a view without a kind", () => {
  assert.deepStrictEqual(partsOf({ count: "2 of 5 loaded" }), {
    title: "Harbour",
    number: null,
    summary: { name: null, text: "2 of 5 loaded", share: null },
  });
});

test("0 is a number, and no count is none", () => {
  assert.strictEqual(partsOf({ count: 0 }).number, 0);
  assert.deepStrictEqual(partsOf({}), {
    title: "Harbour",
    number: null,
    summary: null,
  });
});

describe("the share of the progress", () => {
  test("is there without a count", () => {
    assert.deepStrictEqual(
      partsOf({ progress: { done: 0, total: 4 } }).summary,
      {
        name: null,
        text: null,
        share: 0,
      },
    );
  });

  test("is never more than the whole", () => {
    assert.strictEqual(
      partsOf({ progress: { done: 5, total: 4 } }).summary?.share,
      1,
    );
  });
});
