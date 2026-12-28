import assert from "node:assert";
import { afterEach, describe, test, vi } from "vitest";

import { hashTarget, takeAddressedItem } from "../../src/address.ts";
import { tellHistory } from "../../src/page-history.ts";
import type { Place } from "../../src/rules/places.ts";

afterEach(() => vi.unstubAllGlobals());

function at(hash: string) {
  const location = { hash };
  vi.stubGlobal("location", location);
  vi.stubGlobal("history", {
    replaceState: (_state: unknown, _title: string, address: string) => {
      location.hash = address;
    },
  });
  return location;
}

test("an address without a session names the sessions list", () => {
  at("");
  assert.strictEqual(hashTarget(), null);
});

describe("a place is named in the address and read back from it", () => {
  test.each<[string, string, Place]>([
    ["#s%201", "s 1", "items"],
    ["#s%2F1/initiative", "s/1", "initiative"],
    ["#s/control", "s", "control"],
    ["#starting:made%20up", "starting:made up", "control"],
  ])("%s", (hash, sid, place) => {
    const location = at("");
    tellHistory({ what: "switched", address: { sid, place, item: null } });
    assert.strictEqual(location.hash, hash);
    assert.deepStrictEqual(hashTarget(), { sid, place, item: null });
  });
});

test("an item is taken out of the address, which keeps the session", () => {
  const location = at("#s%201/item/one");
  assert.deepStrictEqual(takeAddressedItem(), {
    sid: "s 1",
    place: "items",
    item: "one",
  });
  assert.strictEqual(location.hash, "#s%201");
  assert.strictEqual(takeAddressedItem(), null);
});

test("the address of the sessions list is the page's own, with its query and without a fragment", () => {
  const replaceState = vi.fn();
  vi.stubGlobal("location", {
    pathname: "/board/",
    search: "?theme=dark",
    hash: "#s/control",
  });
  vi.stubGlobal("history", { replaceState });
  tellHistory({ what: "left" });
  assert.deepStrictEqual(
    replaceState.mock.calls.map(([, , address]) => address),
    ["/board/?theme=dark"],
  );
});

test("an address without an item is left alone", () => {
  const location = at("#s/control");
  assert.strictEqual(takeAddressedItem(), null);
  assert.strictEqual(location.hash, "#s/control");
});
