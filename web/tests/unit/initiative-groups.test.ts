import assert from "node:assert";
import { test } from "vitest";

import { groupOf } from "../../src/rules/initiative-section.ts";
import cases from "../fixtures/initiative-groups.json";

/* The server counts the phases of each group by the same cases. */
for (const { name, status, text, mark, group } of cases)
  test(`the group of a phase: ${name}`, () => {
    const phase = { id: "1", title: "Phase", status, says: { text, mark } };
    assert.strictEqual(groupOf(phase), group);
  });
