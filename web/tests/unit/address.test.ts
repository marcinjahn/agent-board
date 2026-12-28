import assert from "node:assert";
import { afterEach, describe, test, vi } from "vitest";

import {
  hashTarget,
  showFragment,
  takeAddressedItem,
} from "../../src/address.ts";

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

describe("what the address names", () => {
  test.each([
    ["", { sid: "", view: "overview", item: null }],
    ["#s%201", { sid: "s 1", view: "overview", item: null }],
    ["#s%2F1/control", { sid: "s/1", view: "control", item: null }],
    [
      "#s%201/item/loan%2Fperiod%20%C5%BC",
      { sid: "s 1", view: "overview", item: "loan/period ż" },
    ],
    ["#s/item/control", { sid: "s", view: "overview", item: "control" }],
    ["#s/item/", { sid: "s", view: "overview", item: null }],
    ["#s/item", { sid: "s", view: "overview", item: null }],
    ["#s/item/%E0%A4", { sid: "s", view: "overview", item: null }],
    ["#s/other", { sid: "s", view: "overview", item: null }],
    [
      "#starting:made%20up",
      { sid: "starting:made up", view: "control", item: null },
    ],
  ])("%s", (hash, target) => {
    at(hash);
    assert.deepStrictEqual(hashTarget(), target);
  });
});

test("an item is taken out of the address, which keeps the session", () => {
  const location = at("#s%201/item/one");
  assert.deepStrictEqual(takeAddressedItem(), {
    sid: "s 1",
    view: "overview",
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
  showFragment(null, "overview");
  assert.deepStrictEqual(replaceState.mock.calls, [
    [null, "", "/board/?theme=dark"],
  ]);
});

test("an address without an item is left alone", () => {
  const location = at("#s/control");
  assert.strictEqual(takeAddressedItem(), null);
  assert.strictEqual(location.hash, "#s/control");
});
