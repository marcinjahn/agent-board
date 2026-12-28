import assert from "node:assert";
import { test } from "vitest";

import {
  hasSearchField,
  type SearchFacts,
} from "../../src/rules/search-field.ts";

const NOTHING: SearchFacts = {
  items: 0,
  views: false,
  text: "",
  focused: false,
};

const field = (facts: Partial<SearchFacts>) =>
  hasSearchField({ ...NOTHING, ...facts });

test("the search field is there wherever there is something to find", () => {
  assert.strictEqual(field({ items: 1 }), true);
  assert.strictEqual(field({ views: true }), true);
  assert.strictEqual(field({}), false);
});

test("the search field stays while it holds a text or has the focus", () => {
  assert.strictEqual(field({ text: "labels" }), true);
  assert.strictEqual(field({ focused: true }), true);
});
