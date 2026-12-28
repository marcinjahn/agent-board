import assert from "node:assert";
import { describe, test } from "vitest";

import {
  landingAt,
  placeOfKey,
  placeOnEntering,
  placeRemembered,
  placesOf,
  viewOf,
} from "../../src/rules/places.ts";
import type { PlaceFacts } from "../../src/rules/places.ts";

function facts(changes: Partial<PlaceFacts> = {}): PlaceFacts {
  return {
    starting: false,
    hasInitiative: true,
    hasTerminal: true,
    ...changes,
  };
}

const STARTING = facts({ starting: true, hasInitiative: false });

describe("the places of a session", () => {
  test.each([
    ["with an initiative", facts(), ["items", "initiative", "control"]],
    [
      "without an initiative",
      facts({ hasInitiative: false }),
      ["items", "control"],
    ],
    [
      "without a terminal",
      facts({ hasTerminal: false }),
      ["items", "initiative"],
    ],
    ["that is starting", STARTING, ["control"]],
  ])("%s", (_name, session, places) => {
    assert.deepStrictEqual(placesOf(session), places);
  });
});

test("only the control is a view of its own, so the initiative is never remembered", () => {
  assert.strictEqual(viewOf("items"), "overview");
  assert.strictEqual(viewOf("initiative"), "overview");
  assert.strictEqual(viewOf("control"), "control");
});

test("a session entered from the list opens at its items, a starting one at its terminal", () => {
  assert.strictEqual(placeOnEntering(facts()), "items");
  assert.strictEqual(placeOnEntering(STARTING), "control");
});

test("the remembered view leads to the control only where there is one", () => {
  assert.strictEqual(placeRemembered("control", facts()), "control");
  assert.strictEqual(placeRemembered("overview", facts()), "items");
  assert.strictEqual(
    placeRemembered("control", facts({ hasTerminal: false })),
    "items",
  );
  assert.strictEqual(placeRemembered("overview", STARTING), "control");
});

test("a place the session has is kept", () => {
  for (const place of placesOf(facts()))
    assert.deepStrictEqual(landingAt(place, facts()), {
      place,
      corrected: false,
    });
});

test("a place the session lacks becomes its items, and the address is corrected", () => {
  const items = { place: "items", corrected: true };
  assert.deepStrictEqual(
    landingAt("initiative", facts({ hasInitiative: false })),
    items,
  );
  assert.deepStrictEqual(
    landingAt("control", facts({ hasTerminal: false })),
    items,
  );
});

test("a key always means the same place, and nothing where the session lacks it", () => {
  const lacking = facts({ hasInitiative: false });
  assert.deepStrictEqual(
    ["1", "2", "3", "4", "toString"].map((key) => placeOfKey(key, facts())),
    ["items", "initiative", "control", null, null],
  );
  assert.deepStrictEqual(
    ["1", "2", "3"].map((key) => placeOfKey(key, lacking)),
    ["items", null, "control"],
  );
});
