import assert from "node:assert";
import { describe, test } from "vitest";

import { Follower } from "../../src/rules/terminal-size.ts";
import { ANSWER_LIMIT_MS, ARBITER, TODAY } from "./terminal-size-arbiter.ts";
import { PAGES_SETUPS, pagesScript, runPages } from "./terminal-size-model.ts";
import {
  explain,
  explainSession,
  type Hop,
  type Rules,
  runSession,
  SESSION_SETUPS,
  sessionFromPages,
  type SessionScript,
  sessionScript,
  type SessionSetup,
  type SessionStep,
} from "./terminal-size-session.ts";

const SEEDS = 5000;
const SEEDS_TOLD = 1500;
const A = 0;
const B = 1;
/* Indexes of SIZES. */
const SMALL = 0;
const MIDDLE = 1;
const LARGE = 2;

const ONE_PAGE: SessionSetup = { name: "one page", pages: 1, start: "nobody", alone: true };
const TWO_PAGES: SessionSetup = { name: "two pages", pages: 2, start: "nobody" };
const WITH_DESKTOP: SessionSetup = { name: "one page and a desktop", pages: 1, start: "desktop" };
const BOTH_WITH_DESKTOP: SessionSetup = { ...TWO_PAGES, start: "desktop" };

const settle: SessionStep = { do: "settle", timePasses: true };
/* The page is caught up and has not asked for anything yet. */
const joined: SessionStep = { do: "settle" };
const wait = (ms: number): SessionStep => ({ do: "wait", ms });
const room = (page: number, size: number): SessionStep => ({ do: "room", page, size });
const tap = (page: number): SessionStep => ({ do: "used", page, input: false });
const type = (page: number): SessionStep => ({ do: "used", page, input: true });
const show = (page: number): SessionStep => ({ do: "visible", page, on: true });
const hide = (page: number): SessionStep => ({ do: "visible", page, on: false });
const stall = (on: boolean): SessionStep => ({ do: "stall", on });
const up = (page: number): SessionStep => ({ do: "pass", page, way: "up" });
const down = (page: number): SessionStep => ({ do: "pass", page, way: "down" });
const move = (page: number, ...hops: Hop[]): SessionStep[] =>
  hops.map((hop) => ({ do: "move", hop, page }));
const times = (count: number, step: SessionStep): SessionStep[] => Array(count).fill(step);

/* `seed` orders what the steps leave open. */
function script(size: number, rooms: number[], steps: SessionStep[], seed = 1): SessionScript {
  return { seed, size, rooms, desktops: [size, size], steps };
}

function play(rules: Rules, setup: SessionSetup, script: SessionScript) {
  const log: string[] = [];
  const result = runSession(rules, setup, script, log);
  return { ...result, log: log.join("\n") };
}

const fromPages = (key: string, seed: number) => {
  const setup = PAGES_SETUPS.get(key)!;
  return sessionFromPages(setup, pagesScript(seed, setup));
};

const WRONG_OWNER = "a page is wrong about the owner";
const WRONG_SIZE = "the size is not that of its owner's room";
const UNUSED_OWNER = "a page nobody uses owns the size";

type Case = {
  name: string;
  setup: SessionSetup;
  script: SessionScript;
  /* How it ends while each page works out by itself what became of its requests. */
  inferred: string | null;
  /* What has to happen on the way with either rule. */
  shows?: RegExp;
};

const requestsWhileTheRoomGoesBackAndForth = [
  joined,
  wait(260),
  room(A, SMALL),
  tap(A),
  up(A),
  room(A, LARGE),
  wait(260),
  down(A),
  down(A),
  up(A),
  down(A),
  room(A, SMALL),
];

const CASES: Case[] = [
  {
    name: "a page that is hidden and shown again before its release is written",
    setup: ONE_PAGE,
    script: script(SMALL, [LARGE], [
      settle,
      hide(A),
      show(A),
      ...move(A, "up", "up"),
      settle,
      tap(A),
      settle,
    ]),
    inferred: WRONG_OWNER,
  },
  {
    name: "a page hidden after it lost the size and before its own request is handled",
    setup: TWO_PAGES,
    script: script(SMALL, [SMALL, MIDDLE], [
      settle,
      tap(A),
      settle,
      tap(B),
      up(B),
      room(A, LARGE),
      wait(260),
      ...move(A, "relay", "down"),
      hide(A),
    ]),
    inferred: UNUSED_OWNER,
  },
  {
    name: "a tap while the terminal briefly has the room's size and another is on its way",
    setup: ONE_PAGE,
    script: script(SMALL, [LARGE], [...requestsWhileTheRoomGoesBackAndForth, tap(A), wait(260)]),
    inferred: WRONG_SIZE,
  },
  {
    name: "a key typed on one page crosses the other page's request",
    setup: TWO_PAGES,
    script: script(SMALL, [SMALL, LARGE], [settle, tap(A), settle, type(A), tap(B), up(B), up(A)]),
    inferred: WRONG_SIZE,
  },
  {
    name: "the screen is sent again between a request and its answer",
    setup: WITH_DESKTOP,
    script: script(SMALL, [LARGE], [
      joined,
      wait(260),
      { do: "resend", page: A },
      up(A),
      ...times(4, down(A)),
      hide(A),
    ]),
    inferred: UNUSED_OWNER,
  },
  {
    name: "several requests are on their way while the room goes back and forth",
    setup: ONE_PAGE,
    script: script(SMALL, [LARGE], [...requestsWhileTheRoomGoesBackAndForth, wait(260)]),
    inferred: WRONG_SIZE,
  },
  {
    name: "a focus change crosses a request of the only page",
    ...fromPages("one2", 146024),
    inferred: WRONG_SIZE,
  },
  {
    name: "a key typed while the last desktop terminal leaves",
    setup: WITH_DESKTOP,
    script: script(
      MIDDLE,
      [SMALL],
      [type(A), { do: "desktop", act: "leave", desktop: 0 }, hide(A)],
      6159,
    ),
    inferred: WRONG_SIZE,
  },
  {
    name: "a desktop terminal attaches, takes the size, resizes and leaves",
    setup: WITH_DESKTOP,
    script: script(SMALL, [LARGE], [
      settle,
      { do: "desktop", act: "join", desktop: 1 },
      { do: "desktop", act: "type", desktop: 1 },
      settle,
      { do: "desktop", act: "resize", desktop: 1, size: MIDDLE },
      settle,
      { do: "desktop", act: "leave", desktop: 1 },
    ]),
    inferred: null,
    shows: /owner and size: desktop 3 80x24 -> desktop 3 100x30/,
  },
  {
    name: "a room change of one page finds an equal size the other page asked for",
    ...fromPages("two1", 18144),
    inferred: WRONG_SIZE,
  },
  {
    name: "a key typed on a page whose release was replaced crosses the other page's request",
    ...fromPages("two4", 131672),
    inferred: WRONG_SIZE,
  },
  {
    name: "a connection still owns the size after its page went",
    setup: BOTH_WITH_DESKTOP,
    script: script(SMALL, [LARGE, MIDDLE], [
      settle,
      tap(A),
      settle,
      stall(true),
      type(A),
      { do: "drop", page: A, noticed: false, back: false },
      wait(5200),
      stall(false),
    ]),
    inferred: null,
    shows: /drop A[^]*wait ms 5200[^]*owner and size: A#1 120x40 -> nobody[^]*\(5000 ms pass\)/,
  },
  {
    name: "a waiting request is carried over to a new connection",
    setup: WITH_DESKTOP,
    script: script(SMALL, [LARGE], [
      joined,
      wait(260),
      ...move(A, "up"),
      { do: "rejoin", page: A },
      ...move(A, "host", "relay", "host", "relay", "down", "host"),
      ...times(3, down(A)),
      hide(A),
    ]),
    inferred: UNUSED_OWNER,
  },
  {
    name: "a page that comes back asks behind its old connection",
    setup: BOTH_WITH_DESKTOP,
    script: script(SMALL, [LARGE, MIDDLE], [
      settle,
      tap(A),
      settle,
      stall(true),
      type(A),
      { do: "drop", page: A, noticed: true, back: true },
      joined,
      wait(1100),
      stall(false),
      up(A),
      down(A),
      up(A),
      ...times(3, down(A)),
      wait(260),
      up(A),
    ]),
    inferred: null,
    shows: /relay A#3 takes fit[^]*handles A#1's close[^]*relay A#3 writes take/,
  },
  {
    name: "a page that comes back asks before the server misses its old connection",
    setup: BOTH_WITH_DESKTOP,
    script: script(SMALL, [LARGE, MIDDLE], [
      settle,
      tap(A),
      settle,
      { do: "drop", page: A, noticed: false, back: true },
    ]),
    inferred: null,
    shows: /owner and size: A#1 120x40 -> A#3 120x40/,
  },
  {
    name: "a shell's page falls behind while its request waits and the other page takes the size",
    setup: TWO_PAGES,
    script: script(SMALL, [MIDDLE, LARGE], [
      joined,
      wait(260),
      ...move(B, "up"),
      { do: "rejoin", page: B },
      ...move(B, "host", "relay"),
      up(A),
      ...move(B, "host", "relay", "down", "host"),
      ...times(3, down(B)),
      hide(B),
    ]),
    inferred: UNUSED_OWNER,
  },
  {
    name: "a shell's page comes back while the other page takes the size",
    setup: TWO_PAGES,
    script: script(SMALL, [LARGE, MIDDLE], [
      settle,
      tap(A),
      settle,
      type(A),
      { do: "drop", page: A, noticed: false, back: true },
      tap(B),
      up(B),
      room(B, SMALL),
    ]),
    inferred: null,
    shows: /owner and size: A#1 120x40 -> B#2 100x30[^]*A#3/,
  },
];

type Told = { name: string; setup: SessionSetup; script: SessionScript; shows: RegExp };

/* What only one arbiter for all pages has to get right. */
const TOLD: Told[] = [
  {
    name: "a session host that does nothing leaves no request unanswered for longer than the limit",
    setup: ONE_PAGE,
    script: script(SMALL, [LARGE], [
      settle,
      stall(true),
      room(A, MIDDLE),
      wait(260),
      joined,
      wait(ANSWER_LIMIT_MS),
      joined,
      stall(false),
    ]),
    shows: /sends keep[^]*gets fact \d+: owner you, 120x40, answered 2 not yet\n[^]*stall on false/,
  },
  {
    name: "a page is told that it owns the size and which size in one fact",
    setup: ONE_PAGE,
    script: script(SMALL, [LARGE], [settle]),
    shows: /^(?![^]*owner you, 80x24)[^]*owner none, 80x24[^]*owner you, 120x40/,
  },
  {
    name: "the screen that is sent again comes with the latest fact",
    setup: ONE_PAGE,
    script: script(SMALL, [LARGE], [settle, { do: "resend", page: A }, joined]),
    shows: /(fact \d+: owner you, 120x40, answered 1 applied)\n[^]*resend A[^]*\1\n[^]*no more/,
  },
  {
    name: "a confirmation overtakes the screen that is sent again",
    setup: ONE_PAGE,
    script: script(SMALL, [LARGE], [
      joined,
      wait(260),
      ...move(A, "up", "write", "write", "host", "host"),
      { do: "resend", page: A },
    ]),
    shows: /reads handled\n[^]*reads resync\n(?![^]*(refused|not yet))[^]*answered 1 applied/,
  },
  {
    name: "a page is told of another owner before its own connection says so",
    setup: TWO_PAGES,
    script: script(SMALL, [SMALL, LARGE], [
      settle,
      tap(A),
      settle,
      tap(B),
      up(B),
      ...move(B, "relay", "relay"),
      ...move(A, "down"),
      joined,
    ]),
    shows: /A gets fact \d+: owner page, 120x40[^]*relay A#1 reads responder false/,
  },
  {
    name: "a session host that confirms nothing is believed by what it sends",
    setup: { ...WITH_DESKTOP, unsaid: "mute" },
    script: script(SMALL, [LARGE], [settle, room(A, MIDDLE)]),
    shows: /handles A#1's confirm\n(?![^]*reads handled)[^]*owner you, 100x30, answered 2 applied/,
  },
  {
    name: "a desktop terminal takes the size right after a page did",
    setup: WITH_DESKTOP,
    script: script(SMALL, [LARGE], [
      joined,
      wait(260),
      up(A),
      { do: "desktop", act: "type", desktop: 0 },
    ]),
    shows: /A gets fact \d+: owner none, 80x24, answered 1 refused/,
  },
  {
    name: "a server that starts again counts its facts from the beginning",
    setup: ONE_PAGE,
    script: script(SMALL, [LARGE], [
      settle,
      room(A, MIDDLE),
      settle,
      room(A, SMALL),
      settle,
      { do: "restart" },
      settle,
    ]),
    shows: /gets fact 4: [^]*restart[^]*gets fact 1: /,
  },
];

/* Rare orders that no short script shows, each found among many seeds. */
const RARE: [string, number, string][] = [
  ["return", 36763, "the connection that read the size last is gone"],
  ["mute", 81252, "typing makes the owner before a host that confirms nothing does the request"],
  ["alone", 15341, "a request is confirmed on a connection that was replaced"],
  ["alone", 50396, "the screen is sent again twice within one round trip"],
  ["allshell", 5771, "the screen is sent again with a request on its way"],
  ["alone", 3738221, "a host that confirms does so after the limit"],
];

describe("a page that works out by itself what became of its requests", () => {
  const FAILURES: Record<string, number> = {
    two1: 13,
    two2: 13,
    two3: 181,
    two4: 200,
    one1: 6,
    one2: 6,
    one3: 7,
    one4: 92,
    turns1: 0,
    turns2: 0,
    turns3: 10,
    turns4: 16,
  };

  test.each([...PAGES_SETUPS])("does not settle for a known count of seeds of %s", (key, setup) => {
    let failures = 0;
    for (let seed = 1; seed <= SEEDS; seed++) {
      if (runPages(Follower, setup, pagesScript(seed, setup))) failures += 1;
    }
    assert.equal(failures, FAILURES[key]);
  });

  test.each(CASES)("ends as known: $name", ({ setup, script, inferred, shows }) => {
    const { whole, log } = play(TODAY, setup, script);
    assert.equal(whole, inferred, log);
    if (shows) assert.match(log, shows);
  });
});

describe("a page that is told what became of its requests", () => {
  test.each([...SESSION_SETUPS])("every viewer agrees for every seed of %s", (key, setup) => {
    for (let seed = 1; seed <= SEEDS_TOLD; seed++) {
      const { settled, whole } = runSession(ARBITER, setup, sessionScript(seed, setup));
      if (settled || whole) assert.fail(explainSession(ARBITER, key, seed));
    }
  });

  test.each([...PAGES_SETUPS.keys()])("every viewer agrees for every seed of %s", (key) => {
    for (let seed = 1; seed <= SEEDS_TOLD; seed++) {
      const { setup, script } = fromPages(key, seed);
      const { settled, whole } = runSession(ARBITER, setup, script);
      if (settled || whole) assert.fail(explain(ARBITER, `${key} seed ${seed}`, setup, script));
    }
  });

  test.each(CASES)("every viewer agrees after: $name", ({ setup, script }) => {
    const { settled, whole, log } = play(ARBITER, setup, script);
    assert.deepEqual({ settled, whole }, { settled: null, whole: null }, log);
  });

  test.each(TOLD)("$name", ({ setup, script, shows }) => {
    const { settled, whole, log } = play(ARBITER, setup, script);
    assert.deepEqual({ settled, whole }, { settled: null, whole: null }, log);
    assert.match(log, shows);
  });

  test.each(RARE)("every viewer agrees for %s seed %i: %s", (key, seed) => {
    const setup = SESSION_SETUPS.get(key)!;
    const { settled, whole } = runSession(ARBITER, setup, sessionScript(seed, setup));
    if (settled || whole) assert.fail(explainSession(ARBITER, key, seed));
  });
});
