import assert from "node:assert";
import { readFileSync } from "node:fs";
import { afterAll, test } from "vitest";

import {
  isSilenced,
  pauseOf,
  pausedAndSilenced,
  wordsSince,
} from "../../src/rules/paused-and-silenced.ts";
import type { PausedAndSilencedFacts } from "../../src/rules/paused-and-silenced.ts";
import table from "../fixtures/paused-and-silenced.json";

const ASKED = "2026-01-01T10:00:00.000Z";
const PAUSED = "2026-01-01T10:05:00.000Z";
const RESUMED = "2026-01-01T11:00:00.000Z";
const PAUSE = {
  state: "paused",
  forced: false,
  askedAt: ASKED,
  words: "Paused",
};

/* The cases leave out the words of the pause itself, which the server words and sends with it. */
function asSent(
  session: PausedAndSilencedFacts,
  words: string | null,
): PausedAndSilencedFacts {
  const { pause, resuming, resumeFailed } = session;
  return pause && !resuming && !resumeFailed
    ? { ...session, pause: { ...pause, words } }
    : session;
}

let run = 0;

for (const { name, session, ordinary, expected } of table.cases)
  test(`of a pause and a silence: ${name}`, () => {
    run += 1;
    assert.deepStrictEqual(
      pausedAndSilenced(asSent(session, expected.words), ordinary),
      expected,
    );
  });

afterAll(() => {
  const file = new URL("../fixtures/paused-and-silenced.json", import.meta.url);
  const named = readFileSync(file, "utf8").match(/"ordinary":/g) ?? [];
  assert.ok(named.length > 0);
  assert.strictEqual(run, named.length);
});

test("a pause or a silence that cannot be read counts as none", () => {
  for (const pause of [
    null,
    "paused",
    {},
    { ...PAUSE, state: "napping" },
    { ...PAUSE, forced: "no" },
    { ...PAUSE, askedAt: "today" },
  ])
    assert.strictEqual(pauseOf({ live: true, pause }), null);
  for (const silenced of [null, true, {}, { since: "today" }])
    assert.strictEqual(isSilenced({ silenced }), false);
  assert.strictEqual(isSilenced({ silenced: { since: ASKED } }), true);
});

test("a pause of a session that is not live is not running", () => {
  assert.strictEqual(pauseOf({ live: false, pause: PAUSE })?.notRunning, true);
  assert.strictEqual(
    pauseOf({ live: true, pause: PAUSE })?.notRunning,
    undefined,
  );
});

test("the words of a resumed start are those the server gives", () => {
  const wordsOf = (session: PausedAndSilencedFacts) =>
    pausedAndSilenced(session, { group: "ended", count: 0 }).words;
  assert.strictEqual(
    wordsOf({ resuming: { name: null, words: "Starting it again" } }),
    "Starting it again",
  );
  assert.strictEqual(
    wordsOf({ resumeFailed: { reason: "no room", words: "No room for it" } }),
    "No room for it",
  );
});

test("the time of the words is that of what they tell", () => {
  const sinceOf = (fields: object, live = true, rest: object = {}) =>
    wordsSince({
      live,
      pause: { ...PAUSE, pausedAt: PAUSED, ...fields },
      ...rest,
    });
  assert.strictEqual(sinceOf({ state: "pausing" }), ASKED);
  assert.strictEqual(sinceOf({}), PAUSED);
  assert.strictEqual(
    sinceOf({ state: "resuming", resumeAskedAt: RESUMED }),
    RESUMED,
  );
  assert.strictEqual(sinceOf({ workingAgain: { since: RESUMED } }), RESUMED);
  assert.strictEqual(sinceOf({}, false), undefined);
  assert.strictEqual(
    sinceOf({}, true, { resuming: { name: null } }),
    undefined,
  );
  assert.strictEqual(wordsSince({ live: true }), undefined);
});
