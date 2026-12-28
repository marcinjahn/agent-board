import assert from "node:assert";
import { test } from "vitest";

import * as PushRules from "../../src/rules/push-rules.ts";
import type { BrowserFacts, OpeningFacts } from "../../src/rules/push-rules.ts";

const BOTH = { needsYou: true, turnEnded: true, reports: false };
const NEITHER = { needsYou: false, turnEnded: false, reports: false };
const NEEDS_YOU = { needsYou: true, turnEnded: false, reports: false };
const TURN_ENDED = { needsYou: false, turnEnded: true, reports: false };
const REPORTS = { needsYou: false, turnEnded: false, reports: true };

/* Bytes whose base64url form has both `-` and `_` and takes no padding. */
const KEY_BYTES = [0xfb, 0xef, 0xff, 0x00, 0x41];
const KEY = Buffer.from(KEY_BYTES).toString("base64url");

const USABLE: BrowserFacts = {
  secure: true,
  offered: true,
  permission: "granted",
  standalone: undefined,
};

function unavailable(facts: Partial<BrowserFacts>) {
  return PushRules.unavailable({ ...USABLE, ...facts });
}

test("notifications can be used when offered and not denied", () => {
  assert.strictEqual(unavailable({}), "");
  assert.strictEqual(unavailable({ permission: "default" }), "");
  assert.strictEqual(unavailable({ standalone: false }), "");
});

test("an address that is not secure is named before any other reason", () => {
  assert.strictEqual(
    unavailable({
      secure: false,
      offered: false,
      permission: "denied",
      standalone: false,
    }),
    "Browser notifications are unavailable here: this address is not a secure origin. They work at the board's https address, and at its loopback address on the computer that runs it.",
  );
});

test("an Apple browser tab is told to add the page to the Home Screen", () => {
  assert.strictEqual(
    unavailable({
      offered: false,
      permission: "denied",
      standalone: false,
    }),
    "Add to Home Screen, then open the board from there.",
  );
});

test("a browser without notifications is said not to offer them", () => {
  for (const standalone of [undefined, true])
    assert.strictEqual(
      unavailable({ offered: false, permission: undefined, standalone }),
      "Browser notifications are unavailable: this browser does not offer them.",
    );
});

test("denied notifications are said to be blocked in the settings", () => {
  assert.strictEqual(
    unavailable({ permission: "denied" }),
    "Browser notifications are unavailable: they are blocked for this page in the browser's settings.",
  );
});

test("a host with push off has a line with its reason", () => {
  assert.strictEqual(
    PushRules.hostLine({
      on: false,
      reason: "it is switched off",
      maySubscribe: false,
      reasonNot: "push is off",
    }),
    "Push notifications are off on the board's computer (AGENT_BOARD_PUSH_NOTIFICATIONS): it is switched off.",
  );
});

test("a host with push on, or one that gave no answer, has no line", () => {
  assert.strictEqual(
    PushRules.hostLine({ on: true, publicKey: KEY, maySubscribe: true }),
    "",
  );
  assert.strictEqual(
    PushRules.hostLine({
      on: true,
      publicKey: KEY,
      maySubscribe: false,
      reasonNot: "this computer cannot be subscribed",
    }),
    "",
  );
  assert.strictEqual(PushRules.hostLine(null), "");
});

test("a failure to subscribe is said with one full stop", () => {
  const line =
    "This device is notified only while the board is open here: there are too many devices.";
  assert.strictEqual(PushRules.failureLine("there are too many devices"), line);
  assert.strictEqual(
    PushRules.failureLine("there are too many devices."),
    line,
  );
});

test("a failure without a reason is the browser's", () => {
  for (const reason of [undefined, null, ""])
    assert.strictEqual(
      PushRules.failureLine(reason),
      "This device is notified only while the board is open here: the browser could not subscribe.",
    );
});

test("a failure at an opening is the browser's only where the browser failed", () => {
  const line = "This device is notified only while the board is open here: ";
  for (const [status, sentence, reason] of [
    [0, "", "could not reach the board."],
    [500, "", "HTTP 500."],
    [403, "there are too many devices.", "there are too many devices."],
    [null, "", "the browser could not subscribe."],
  ] as const)
    assert.strictEqual(
      PushRules.failureLine(PushRules.openingFailureReason(status, sentence)),
      line + reason,
    );
});

test("a failed press says that the board was not reached or why nothing changed", () => {
  const refused = "Could not change the notifications: ";
  for (const [press, line] of [
    [
      { on: true, status: 0, sentence: "" },
      "Could not reach the board. Try again.",
    ],
    [
      { on: true, status: 403, sentence: "there are too many devices" },
      refused + "there are too many devices.",
    ],
    [
      { on: false, status: 403, sentence: "there are too many devices." },
      refused + "there are too many devices.",
    ],
    [{ on: false, status: 500, sentence: "" }, refused + "HTTP 500."],
    [
      { on: true, status: null, sentence: "" },
      refused + "the browser could not subscribe.",
    ],
    [
      { on: false, status: null, sentence: "" },
      refused + "the browser did not answer.",
    ],
  ] as const)
    assert.strictEqual(PushRules.pressFailureLine(press), line);
});

test("a public key is turned into its bytes", () => {
  assert.match(KEY, /-.*_|_.*-/);
  const bytes = PushRules.keyBytes(KEY);
  assert.ok(bytes instanceof Uint8Array);
  assert.deepStrictEqual([...bytes], KEY_BYTES);
});

test("a subscription's key is compared byte by byte", () => {
  const buffer = (bytes: number[]) => new Uint8Array(bytes).buffer;
  assert.strictEqual(PushRules.sameKey(buffer(KEY_BYTES), KEY), true);
  assert.strictEqual(
    PushRules.sameKey(buffer([...KEY_BYTES.slice(0, -1), 0x42]), KEY),
    false,
  );
  assert.strictEqual(
    PushRules.sameKey(buffer(KEY_BYTES.slice(0, -1)), KEY),
    false,
  );
  assert.strictEqual(PushRules.sameKey(null, KEY), false);
});

const HELD: OpeningFacts = {
  device: "d1",
  on: BOTH,
  permission: "granted",
  maySubscribe: true,
  subscribed: true,
  sameKey: true,
};

function opening(facts: Partial<OpeningFacts>) {
  return PushRules.opening({ ...HELD, ...facts });
}

test("an opening never subscribes a browser for the first time", () => {
  for (const device of [null, ""]) {
    assert.strictEqual(opening({ device, subscribed: false }), "nothing");
    assert.strictEqual(opening({ device, on: NEITHER }), "nothing");
  }
});

test("an opening drops the subscription when every switch is off", () => {
  assert.strictEqual(opening({ on: NEITHER }), "drop");
  assert.strictEqual(
    opening({ on: NEITHER, permission: "denied", maySubscribe: false }),
    "drop",
  );
});

test("an opening does nothing without permission or leave to subscribe", () => {
  for (const permission of ["default", "denied"] as const)
    assert.strictEqual(opening({ permission, subscribed: false }), "nothing");
  assert.strictEqual(
    opening({ maySubscribe: false, subscribed: false }),
    "nothing",
  );
});

test("an opening subscribes again without a subscription of the host's key", () => {
  assert.strictEqual(
    opening({ subscribed: false, sameKey: false }),
    "subscribe",
  );
  assert.strictEqual(opening({ sameKey: false }), "subscribe");
});

test("an opening checks a subscription of the host's key", () => {
  for (const on of [BOTH, NEEDS_YOU, TURN_ENDED, REPORTS])
    assert.strictEqual(opening({ on }), "check");
});

test("a device the host no longer holds is stored", () => {
  assert.strictEqual(PushRules.afterCheck({ held: false }, BOTH), "store");
});

test("a held device with another switch is switched", () => {
  const answer = { held: true as const, id: "d1", ...BOTH };
  assert.strictEqual(PushRules.afterCheck(answer, NEEDS_YOU), "switch");
  assert.strictEqual(PushRules.afterCheck(answer, TURN_ENDED), "switch");
  assert.strictEqual(
    PushRules.afterCheck(answer, { ...BOTH, reports: true }),
    "switch",
  );
});

test("a server that sends no switch for reports is not asked to change it", () => {
  const answer = {
    held: true as const,
    id: "d1",
    needsYou: true,
    turnEnded: false,
  };
  for (const reports of [true, false])
    assert.strictEqual(
      PushRules.afterCheck(answer, { ...NEEDS_YOU, reports }),
      "keep",
    );
});

test("a held device with the same switches is kept", () => {
  const answer = { held: true as const, id: "d1", ...NEEDS_YOU };
  assert.strictEqual(PushRules.afterCheck(answer, NEEDS_YOU), "keep");
});

test("a subscribing the host refuses is given up", () => {
  for (const device of [null, "d1"]) {
    assert.strictEqual(PushRules.givesUp(device, 409), true);
  }
});

test("only a device already subscribed outlasts a failing browser or host", () => {
  for (const status of [null, 0, 500, 503]) {
    assert.strictEqual(PushRules.givesUp("d1", status), false);
    assert.strictEqual(PushRules.givesUp(null, status), true);
  }
});

test("a store request has the subscription and every switch", () => {
  const subscription = {
    toJSON: () => ({
      endpoint: "https://board.check.test/push/1",
      expirationTime: null,
      keys: { p256dh: "public", auth: "secret" },
    }),
  };
  assert.deepStrictEqual(PushRules.storeRequest(subscription, NEEDS_YOU), {
    endpoint: "https://board.check.test/push/1",
    keys: { p256dh: "public", auth: "secret" },
    needsYou: true,
    turnEnded: false,
    reports: false,
  });
});

test("a check request names the switches only when given them", () => {
  const endpoint = "https://board.check.test/push/1";
  assert.deepStrictEqual(PushRules.checkRequest(endpoint), { endpoint });
  assert.deepStrictEqual(PushRules.checkRequest(endpoint, TURN_ENDED), {
    endpoint,
    needsYou: false,
    turnEnded: true,
    reports: false,
  });
});

test("the board is told the device only while the page is visible", () => {
  assert.strictEqual(
    PushRules.boardQuery("a b&c", true),
    "?visibleTo=a%20b%26c",
  );
  assert.strictEqual(PushRules.boardQuery("d1", false), "");
  assert.strictEqual(PushRules.boardQuery(null, true), "");
});
