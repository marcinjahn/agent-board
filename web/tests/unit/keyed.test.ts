import assert from "node:assert";
import { signal } from "@preact/signals";
import { test } from "vitest";

import { drop, put } from "../../src/stores/keyed.ts";

test.each([
  ["with a prototype", Object.prototype],
  ["without a prototype", null],
])("a record %s is replaced by a changed copy of its kind", (_, prototype) => {
  const first: Record<string, number> = Object.assign(Object.create(prototype), {
    a: 1,
  });
  const record = signal(first);

  put(record, "b", 2);
  const second = record.value;
  drop(record, "a");
  const third = record.value;

  assert.deepStrictEqual({ ...first }, { a: 1 });
  assert.deepStrictEqual({ ...second }, { a: 1, b: 2 });
  assert.deepStrictEqual({ ...third }, { b: 2 });
  assert.strictEqual(Object.getPrototypeOf(second), prototype);
  assert.strictEqual(Object.getPrototypeOf(third), prototype);
});
