/* The quiet line of a page whose host does not answer. */

import assert from "node:assert";
import { afterEach, beforeEach, test, vi } from "vitest";

import { awayLine, keptAge } from "../../src/rules/host-away.ts";

const READ_AT = Date.parse("2026-01-01T12:00:00Z");
const MINUTE = 60000;

beforeEach(() => {
  vi.useFakeTimers();
  vi.setSystemTime(READ_AT);
});
afterEach(() => vi.useRealTimers());

/* The words with ordinary spaces. */
const plain = (words: string) => words.replaceAll("\u00a0", " ");

test("the kept board's age goes on with the clock", () => {
  assert.strictEqual(plain(keptAge(READ_AT)), "Last read just now");
  vi.setSystemTime(READ_AT + 5 * MINUTE);
  assert.strictEqual(plain(keptAge(READ_AT)), "Last read 5 min ago");
  vi.setSystemTime(READ_AT + 150 * MINUTE);
  assert.strictEqual(plain(keptAge(READ_AT)), "Last read 2 h ago");
});

test("a board that was read has no age", () => {
  assert.strictEqual(keptAge(null), "");
});

test("the line says what does not answer and how old the page is, and nothing while all is well", () => {
  vi.setSystemTime(READ_AT + 5 * MINUTE);
  const line = (offline: boolean, keptFrom: number | null) =>
    plain(awayLine({ offline, keptFrom }));
  assert.strictEqual(line(false, null), "");
  assert.strictEqual(line(true, null), "Reconnecting…");
  assert.strictEqual(line(false, READ_AT), "Last read 5 min ago");
  assert.strictEqual(
    line(true, READ_AT),
    "Reconnecting… · Last read 5 min ago",
  );
});
