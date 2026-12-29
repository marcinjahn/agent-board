import assert from "node:assert";
import { test } from "vitest";

import {
  ago,
  duration,
  tookFor,
  WIDEST_AGO,
} from "../../src/rules/time-ago.ts";

const START = "2026-01-01T10:00:00Z";
const SECOND = 1;
const MINUTE = 60 * SECOND;
const HOUR = 60 * MINUTE;
const DAY = 24 * HOUR;

const after = (seconds: number) =>
  new Date(Date.parse(START) + seconds * 1000).toISOString();

test("a duration is rounded down to the minute and has two units at most", () => {
  const expected: [seconds: number, text: string][] = [
    [0, "under 1 min"],
    [59 * SECOND, "under 1 min"],
    [60 * SECOND, "1 min"],
    [59 * MINUTE + 59 * SECOND, "59 min"],
    [60 * MINUTE, "1 h"],
    [80 * MINUTE, "1 h 20 min"],
    [23 * HOUR + 59 * MINUTE, "23 h 59 min"],
    [24 * HOUR, "1 d"],
    [24 * HOUR + 59 * MINUTE, "1 d"],
    [27 * HOUR, "1 d 3 h"],
    [76 * HOUR, "3 d 4 h"],
  ];
  for (const [seconds, text] of expected) {
    assert.strictEqual(duration(START, after(seconds)), text);
  }
});

test("there is no duration without two usable times in their order", () => {
  for (const none of [null, undefined, "", "soon"]) {
    assert.strictEqual(duration(none, START), null);
    assert.strictEqual(duration(START, none), null);
  }
  assert.strictEqual(duration(START, after(-1)), null);
});

test("what a call took is said from a second on, in two units at most", () => {
  const expected: [ms: number, text: string][] = [
    [0, ""],
    [999, ""],
    [1000, "1 s"],
    [59_999, "59 s"],
    [60_000, "1 min"],
    [125_000, "2 min 5 s"],
    [3_600_000, "1 h"],
    [3_905_000, "1 h 5 min"],
  ];
  for (const [ms, text] of expected) assert.strictEqual(tookFor(ms), text);
});

test("a time in the future was just now", () => {
  assert.strictEqual(
    ago(new Date(Date.now() + HOUR * 1000).toISOString()),
    "just now",
  );
});

test("each wording of a time up to 999 days has one of the widest in its form", () => {
  const every = (unit: number, count: number) =>
    Array.from({ length: count }, (_, index) => index * unit);
  const ages = [...every(MINUTE, 60), ...every(HOUR, 24), ...every(DAY, 1000)];
  for (const age of ages) {
    const text = ago(new Date(Date.now() - age * 1000).toISOString());
    const covered = WIDEST_AGO.some((widest) =>
      new RegExp(
        "^" + widest.replace(/0+/, (zeros) => `\\d{1,${zeros.length}}`) + "$",
      ).test(text),
    );
    assert.ok(covered, text);
  }
});
