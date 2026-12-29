import assert from "node:assert";
import { afterEach, beforeEach, test, vi } from "vitest";

import { lineWords, partWords } from "../../src/rules/line-parts.ts";

const NOW = Date.parse("2026-01-01T12:00:00Z");
const SIX_MINUTES_AGO = "2026-01-01T11:54:00Z";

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

test("a part is worded anew each time, as its time passes", () => {
  const part = { text: "Working", since: SIX_MINUTES_AGO };
  partWords(part);
  vi.setSystemTime(NOW + 60_000);
  assert.strictEqual(partWords(part), "Working for\u00a07\u00a0min");
});

test("a part without a time that can be read keeps its text", () => {
  for (const time of ["", "soon"]) {
    assert.strictEqual(partWords({ text: "Working", since: time }), "Working");
    assert.strictEqual(partWords({ text: "Finished", at: time }), "Finished");
  }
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
