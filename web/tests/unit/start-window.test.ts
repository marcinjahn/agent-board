import assert from "node:assert";
import { test } from "vitest";

import {
  opensWindow,
  startWayOf,
  windowAsked,
  type WindowChoice,
} from "../../src/rules/start-window.ts";

/* A host with no desktop: nothing opens a window there, and a session runs without one. */
const NO_DESKTOP = {
  available: false,
  reason: "no desktop",
  notice: "The monitors are off",
  windowChoice: {
    openByDefault: true,
    withoutWindow: { available: true, reason: "" },
  },
};

const choice = (openByDefault: boolean): WindowChoice => ({
  openByDefault,
  withoutWindow: { available: true, reason: "" },
});

test("the switch stands as the server says until it is pressed", () => {
  assert.strictEqual(opensWindow(choice(true), null), true);
  assert.strictEqual(opensWindow(choice(false), null), false);
  assert.strictEqual(opensWindow(choice(true), false), false);
  assert.strictEqual(opensWindow(choice(false), true), true);
});

test("with the switch on the answer for a window holds, and its notice", () => {
  assert.deepStrictEqual(startWayOf(NO_DESKTOP, true), {
    available: false,
    reason: "no desktop",
    notice: "The monitors are off",
  });
});

test("with the switch off the answer without a window holds, and no notice", () => {
  assert.deepStrictEqual(startWayOf(NO_DESKTOP, false), {
    available: true,
    reason: "",
    notice: "",
  });
  const windowOnly = {
    ...NO_DESKTOP,
    available: true,
    reason: "",
    windowChoice: {
      openByDefault: true,
      withoutWindow: { available: false, reason: "no session host" },
    },
  };
  assert.deepStrictEqual(startWayOf(windowOnly, false), {
    available: false,
    reason: "no session host",
    notice: "",
  });
});

test("a window is asked for, or not, only where the switch differs from the setting", () => {
  assert.strictEqual(windowAsked(choice(true), true), undefined);
  assert.strictEqual(windowAsked(choice(false), false), undefined);
  assert.strictEqual(windowAsked(choice(true), false), false);
  assert.strictEqual(windowAsked(choice(false), true), true);
});

test("a server that knows no start without a window is asked as before", () => {
  const older = { ...NO_DESKTOP, windowChoice: null };
  const open = opensWindow(older.windowChoice, false);
  assert.strictEqual(open, true);
  assert.deepStrictEqual(startWayOf(older, open), {
    available: false,
    reason: "no desktop",
    notice: "The monitors are off",
  });
  assert.strictEqual(windowAsked(older.windowChoice, open), undefined);
});
