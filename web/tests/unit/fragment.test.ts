import assert from "node:assert";
import { describe, test } from "vitest";

import {
  STARTING,
  readFragment,
  writeFragment,
} from "../../src/rules/fragment.ts";
import type { Address } from "../../src/rules/fragment.ts";
import * as Server from "../../src/server.ts";

function address(sid: string, changes: Partial<Address> = {}): Address {
  return { sid, place: "items", item: null, ...changes };
}

describe("a fragment that is read and written alike", () => {
  test.each<[string, Address | null]>([
    ["", null],
    ["s%201", address("s 1")],
    ["s%2F1/control", address("s/1", { place: "control" })],
    ["s/initiative", address("s", { place: "initiative" })],
    [
      "s%201/item/loan%2Fperiod%20%C5%BC",
      address("s 1", { item: "loan/period ż" }),
    ],
    ["s/item/control", address("s", { item: "control" })],
    ["starting:made%20up", address("starting:made up", { place: "control" })],
  ])("%s", (fragment, named) => {
    assert.deepStrictEqual(readFragment("#" + fragment), named);
    assert.strictEqual(writeFragment(named), fragment);
  });
});

test.each(["s/other", "s/item", "s/item/", "s/item/%E0%A4", "s/control/x"])(
  "%s names the items of its session",
  (fragment) => {
    assert.deepStrictEqual(readFragment(fragment), address("s"));
  },
);

test.each(["#", "#/control", "#%E0%A4", "#starting:"])(
  "%s names no session, so it is the list",
  (fragment) => {
    assert.strictEqual(readFragment(fragment), null);
  },
);

test("the id of a starting session begins as everywhere on the page", () => {
  assert.strictEqual(STARTING, Server.STARTING);
});
