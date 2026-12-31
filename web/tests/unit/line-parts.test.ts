import assert from "node:assert";
import { afterEach, beforeEach, test, vi } from "vitest";

import * as LineParts from "../../src/rules/line-parts.ts";
import type { LinePart } from "../../src/rules/line-parts.ts";

const { sameParts, saysTime } = LineParts;

const NOW = Date.parse("2026-01-01T12:00:00Z");
const SIX_MINUTES_AGO = "2026-01-01T11:54:00Z";

/* The words as said at the stood time of the test. */
const partWords = (part: LinePart) => LineParts.partWords(part, Date.now());
const partPieces = (part: LinePart) => LineParts.partPieces(part, Date.now());
const lineWords = (parts: LinePart[]) => LineParts.lineWords(parts, Date.now());

beforeEach(() => {
  vi.useFakeTimers({ now: NOW });
});
afterEach(() => vi.useRealTimers());

test("a part says its text, then for how long that lasts or how long ago it was", () => {
  assert.strictEqual(partWords({ text: "2 in work" }), "2 in work");
  assert.strictEqual(
    partWords({ text: "Working", since: SIX_MINUTES_AGO }),
    "Working for\u00a06\u00a0min",
  );
  assert.strictEqual(
    partWords({ text: "Finished", at: SIX_MINUTES_AGO }),
    "Finished 6\u00a0min\u00a0ago",
  );
  assert.strictEqual(
    partWords({ text: "", since: SIX_MINUTES_AGO }),
    "for\u00a06\u00a0min",
  );
});

test("a part of a time on the clock says the time of day today, and the day alone on any other", () => {
  const at = (day: number, hour: number, minute: number) =>
    new Date(2026, 0, day, hour, minute).toISOString();
  const read = { text: "read", clockAt: at(1, 23, 59) };
  vi.setSystemTime(new Date(2026, 0, 1, 23, 59, 30));
  assert.strictEqual(partWords(read), "read 23:59");
  vi.setSystemTime(new Date(2026, 0, 2, 0, 1));
  assert.strictEqual(partWords(read), "read 1\u00a0Jan");
  assert.strictEqual(
    partWords({ text: "read", clockAt: at(2, 0, 0) }),
    "read 00:00",
  );
  for (const clockAt of ["", "soon"])
    assert.strictEqual(partWords({ text: "read", clockAt }), "read");
  assert.ok(saysTime([read]));
  assert.ok(!sameParts([read], [{ text: "read", clockAt: at(1, 9, 0) }]));
});

test("a part is worded anew each time, as its time passes", () => {
  const part = { text: "Working", since: SIX_MINUTES_AGO };
  partWords(part);
  vi.setSystemTime(NOW + 60_000);
  assert.strictEqual(partWords(part), "Working for\u00a07\u00a0min");
});

test("what lasts is counted to the given time, what was is told by the real one", () => {
  const lasting = { text: "Working", since: SIX_MINUTES_AGO };
  const past = { text: "Finished", at: SIX_MINUTES_AGO };
  const words = (counted: number) => [
    LineParts.partWords(lasting, counted),
    LineParts.partWords(past, counted),
  ];
  vi.setSystemTime(NOW + 4 * 60_000);
  assert.deepStrictEqual(words(NOW), [
    "Working for\u00a06\u00a0min",
    "Finished 10\u00a0min\u00a0ago",
  ]);
  assert.deepStrictEqual(words(Date.now()), [
    "Working for\u00a010\u00a0min",
    "Finished 10\u00a0min\u00a0ago",
  ]);
});

test("a part without a time that can be read keeps its text", () => {
  for (const time of ["", "soon"]) {
    assert.strictEqual(partWords({ text: "Working", since: time }), "Working");
    assert.strictEqual(partWords({ text: "Finished", at: time }), "Finished");
  }
});

test("a part holds its time together with the word before it", () => {
  const time = "for\u00a06\u00a0min";
  const pieces = (text: string, since = SIX_MINUTES_AGO) =>
    partPieces({ text, since });
  assert.deepStrictEqual(pieces("waiting for you"), {
    before: "waiting for ",
    held: `you ${time}`,
  });
  assert.deepStrictEqual(pieces("Paused"), {
    before: "",
    held: `Paused ${time}`,
  });
  assert.deepStrictEqual(pieces(""), { before: "", held: time });
  assert.deepStrictEqual(pieces("waiting for you", "soon"), {
    before: "waiting for you",
    held: "",
  });
});

test("a line in one text has all its parts that say something", () => {
  assert.strictEqual(
    lineWords([
      { text: "2 need you" },
      { text: "waiting", since: SIX_MINUTES_AGO },
      { text: "", since: "" },
      { text: "100 of 119 phases" },
    ]),
    "2 need you, waiting for\u00a06\u00a0min, 100 of 119 phases",
  );
  assert.strictEqual(lineWords([]), "");
});

test("what is spoken of a part is heard in place of what is drawn", () => {
  const count = { text: "9 of 16 tasks", spoken: "9 of 16 tasks done" };
  const working = { text: "working", since: SIX_MINUTES_AGO };
  assert.strictEqual(partWords(count), "9 of 16 tasks");
  assert.strictEqual(
    lineWords([count, working]),
    "9 of 16 tasks done, working for\u00a06\u00a0min",
  );
});

test("two lines are the same where each part says the same of the same time", () => {
  const line = () => [{ text: "a" }, { text: "b", at: SIX_MINUTES_AGO }];
  assert.ok(sameParts(line(), line()));
  assert.ok(!sameParts(line(), line().slice(1)));
  assert.ok(!sameParts(line(), [{ text: "a" }, { text: "b" }]));
  assert.ok(!sameParts(line(), line().reverse()));
  assert.ok(!sameParts([{ text: "a" }], [{ text: "a", look: "capped" }]));
});

test("a line says a time where one of its parts does", () => {
  assert.ok(saysTime([{ text: "a" }, { text: "b", since: SIX_MINUTES_AGO }]));
  assert.ok(saysTime([{ text: "a", at: SIX_MINUTES_AGO }]));
  assert.ok(!saysTime([{ text: "a" }, { text: "b", since: "" }]));
  assert.ok(!saysTime([]));
});
