import assert from "node:assert";
import { describe, test } from "vitest";

import { readFragment, writeFragment } from "../../src/rules/fragment.ts";
import type { Address, SessionAddress } from "../../src/rules/fragment.ts";

function address(
  sid: string,
  changes: Partial<SessionAddress> = {},
): SessionAddress {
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
    ["deploys", { sid: null, entry: null }],
    ["deploys/7", { sid: null, entry: "7" }],
    ["deploys/loan%2Fperiod", { sid: null, entry: "loan/period" }],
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

test.each(["deploys/", "deploys/%E0%A4"])(
  "%s names the deploys and no entry of them",
  (fragment) => {
    assert.deepStrictEqual(readFragment(fragment), { sid: null, entry: null });
  },
);

test.each(["#", "#/control", "#%E0%A4", "#starting:"])(
  "%s names no session, so it is the list",
  (fragment) => {
    assert.strictEqual(readFragment(fragment), null);
  },
);
