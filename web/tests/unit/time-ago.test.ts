import assert from "node:assert";
import { afterEach, test, vi } from "vitest";

import {
  ago,
  agoInSeconds,
  agoSpoken,
  clockOrDay,
  duration,
  lasting,
  timeLeft,
  tookFor,
  tookShort,
} from "../../src/rules/time-ago.ts";

afterEach(() => vi.useRealTimers());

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

test("the time that is left is rounded down, in two units at most, without a place to break", () => {
  const expected: [seconds: number, text: string][] = [
    [-MINUTE, "under\u00a01\u00a0min"],
    [59 * SECOND, "under\u00a01\u00a0min"],
    [60 * SECOND, "1\u00a0min"],
    [2 * HOUR + 59 * SECOND, "2\u00a0h"],
    [2 * HOUR + 14 * MINUTE, "2\u00a0h\u00a014\u00a0min"],
    [24 * HOUR + 59 * MINUTE, "1\u00a0d"],
    [77 * HOUR, "3\u00a0d\u00a05\u00a0h"],
  ];
  for (const [seconds, text] of expected)
    assert.strictEqual(timeLeft(seconds * 1000), text, `${seconds} s`);
});

test("what a call took has a short form in the same units, without the seconds of a minute", () => {
  const expected: [ms: number, text: string][] = [
    [999, ""],
    [59_999, "59s"],
    [125_000, "2m"],
    [3_600_000, "1h"],
    [3_905_000, "1h 5m"],
  ];
  for (const [ms, text] of expected) assert.strictEqual(tookShort(ms), text);
});

test("a time of the same day is its time of day, of another its day alone, which does not break", () => {
  const noon = new Date(2026, 0, 2, 12, 0).getTime();
  const at = (year: number, month: number, day: number, hour: number) =>
    new Date(year, month, day, hour, 5).toISOString();
  assert.strictEqual(clockOrDay(at(2026, 0, 2, 0), noon), "00:05");
  assert.strictEqual(clockOrDay(at(2026, 0, 1, 23), noon), "1\u00a0Jan");
  assert.strictEqual(clockOrDay(at(2025, 11, 28, 9), noon), "28\u00a0Dec");
  for (const none of ["", "soon"])
    assert.strictEqual(clockOrDay(none, noon), "");
});

test("a time in the future was just now", () => {
  assert.strictEqual(
    ago(new Date(Date.now() + HOUR * 1000).toISOString()),
    "just\u00a0now",
  );
});

test("each wording of a time up to 999 days has one of four forms, none of which can break inside its time", () => {
  const every = (unit: number, count: number) =>
    Array.from({ length: count }, (_, index) => index * unit);
  const ages = [...every(MINUTE, 60), ...every(HOUR, 24), ...every(DAY, 1000)];
  vi.useFakeTimers({ now: Date.parse(START) });
  for (const age of ages)
    assert.match(
      ago(after(-age)),
      /^(just\u00a0now|\d{1,2}\u00a0(min|h)\u00a0ago|\d{1,3}\u00a0d\u00a0ago)$/,
    );
});

test("a time is said in the unit it fills, rounded down", () => {
  vi.useFakeTimers({ now: Date.parse(START) });
  const expected: [seconds: number, text: string][] = [
    [29 * SECOND, "just\u00a0now"],
    [59 * SECOND, "just\u00a0now"],
    [60 * SECOND, "1\u00a0min\u00a0ago"],
    [6 * MINUTE, "6\u00a0min\u00a0ago"],
    [6 * MINUTE + 59 * SECOND, "6\u00a0min\u00a0ago"],
    [59 * MINUTE, "59\u00a0min\u00a0ago"],
    [59 * MINUTE + 59 * SECOND, "59\u00a0min\u00a0ago"],
    [60 * MINUTE, "1\u00a0h\u00a0ago"],
    [100 * MINUTE, "1\u00a0h\u00a0ago"],
    [23 * HOUR, "23\u00a0h\u00a0ago"],
    [23 * HOUR + 59 * MINUTE, "23\u00a0h\u00a0ago"],
    [24 * HOUR, "1\u00a0d\u00a0ago"],
    [40 * HOUR, "1\u00a0d\u00a0ago"],
  ];
  for (const [seconds, text] of expected)
    assert.strictEqual(ago(after(-seconds)), text, `${seconds} s`);
  assert.strictEqual(ago("soon"), "");
});

test("a time that is heard has its unit in full, in the singular for one", () => {
  const expected: [seconds: number, text: string][] = [
    [59 * SECOND, "just now"],
    [60 * SECOND, "1 minute ago"],
    [4 * MINUTE + 59 * SECOND, "4 minutes ago"],
    [60 * MINUTE, "1 hour ago"],
    [23 * HOUR, "23 hours ago"],
    [24 * HOUR, "1 day ago"],
    [49 * HOUR, "2 days ago"],
  ];
  for (const [seconds, text] of expected)
    assert.strictEqual(agoSpoken(seconds * 1000), text, `${seconds} s`);
});

test("a reading is told in seconds under a minute, then as any other time", () => {
  vi.useFakeTimers({ now: Date.parse(START) });
  const expected: [seconds: number, text: string][] = [
    [-HOUR, "just\u00a0now"],
    [0, "just\u00a0now"],
    [20 * SECOND, "20\u00a0s\u00a0ago"],
    [59 * SECOND, "59\u00a0s\u00a0ago"],
    [60 * SECOND, "1\u00a0min\u00a0ago"],
  ];
  for (const [seconds, text] of expected)
    assert.strictEqual(agoInSeconds(after(-seconds)), text, `${seconds} s`);
  assert.strictEqual(agoInSeconds("soon"), "");
});

test("what lasts is said from a minute on, in one unit, rounded down and without a place to break", () => {
  vi.useFakeTimers({ now: Date.parse(START) });
  const expected: [seconds: number, text: string][] = [
    [-HOUR, ""],
    [0, ""],
    [59 * SECOND, ""],
    [60 * SECOND, "for\u00a01\u00a0min"],
    [5 * MINUTE + 59 * SECOND, "for\u00a05\u00a0min"],
    [59 * MINUTE + 59 * SECOND, "for\u00a059\u00a0min"],
    [60 * MINUTE, "for\u00a01\u00a0h"],
    [119 * MINUTE, "for\u00a01\u00a0h"],
    [23 * HOUR + 59 * MINUTE, "for\u00a023\u00a0h"],
    [24 * HOUR, "for\u00a01\u00a0d"],
    [95 * HOUR, "for\u00a03\u00a0d"],
  ];
  for (const [seconds, text] of expected)
    assert.strictEqual(
      lasting(after(-seconds), Date.now()),
      text,
      `${seconds} s`,
    );
  for (const none of ["", "soon"])
    assert.strictEqual(lasting(none, Date.now()), "");
});
