import assert from "node:assert";
import { test } from "vitest";

import { searchField, type SearchFacts } from "../../src/rules/search-field.ts";

const NOTHING: SearchFacts = {
  open: 0,
  text: "",
  focused: false,
  unfolded: false,
  findable: false,
};

const field = (facts: Partial<SearchFacts>) => searchField({ ...NOTHING, ...facts });

test("the search field is there while an item is open, and not while none is", () => {
  assert.strictEqual(field({ open: 1, findable: true }).shown, true);
  assert.strictEqual(field({ findable: true }).shown, false);
});

test("with nothing open the search field comes for its key or an unfolded group, and leaves after it", () => {
  const { shown, canCome } = field({ findable: true });
  assert.deepStrictEqual({ shown, canCome }, { shown: false, canCome: true });
  assert.strictEqual(field({ findable: true, focused: true }).shown, true);
  assert.strictEqual(field({ findable: true, unfolded: true }).shown, true);
});

test("the search field cannot come where there is nothing to find", () => {
  assert.deepStrictEqual(field({}), { shown: false, canCome: false });
  assert.deepStrictEqual(field({ unfolded: true }), { shown: false, canCome: false });
});

test("the search field stays while it holds a text or has the focus, whatever is open", () => {
  assert.deepStrictEqual(field({ text: "labels" }), { shown: true, canCome: true });
  assert.deepStrictEqual(field({ focused: true }), { shown: true, canCome: true });
});
