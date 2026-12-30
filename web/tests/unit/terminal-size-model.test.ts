import assert from "node:assert";
import { describe, test } from "vitest";

import {
  ANSWER_LIMIT_MS,
  ARBITER,
  PAGES_GIVE_UP,
  TELLS_NOTHING,
} from "./terminal-size-arbiter.ts";
import { PAGES_SETUPS, pagesScript } from "./terminal-size-model.ts";
import {
  explain,
  explainSession,
  failureOf,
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

const SEEDS = 1500;
const A = 0;
const B = 1;
/* Indexes of SIZES. */
const SMALL = 0;
const MIDDLE = 1;
const LARGE = 2;

const ONE_PAGE: SessionSetup = { name: "one page", pages: 1, start: "nobody", alone: true };
const TWO_PAGES: SessionSetup = { name: "two pages", pages: 2, start: "nobody" };
const WITH_DESKTOP: SessionSetup = { name: "one page and a desktop", pages: 1, start: "desktop" };
const WITH_OLD_FRAMES: SessionSetup = { ...WITH_DESKTOP, oldFrames: true };
const BOTH_WITH_DESKTOP: SessionSetup = { ...TWO_PAGES, start: "desktop" };

const settle: SessionStep = { do: "settle", timePasses: true };
/* The page is caught up and has not asked for anything yet. */
const joined: SessionStep = { do: "settle" };
const wait = (ms: number): SessionStep => ({ do: "wait", ms });
const room = (page: number, size: number): SessionStep => ({ do: "room", page, size });
const tap = (page: number): SessionStep => ({ do: "used", page, input: false });
const type = (page: number): SessionStep => ({ do: "used", page, input: true });
const show = (page: number): SessionStep => ({ do: "visible", page, on: true });
const leave = (page: number): SessionStep => ({ do: "focus", page, on: false });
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

type Case = {
  name: string;
  setup: SessionSetup;
  script: SessionScript;
  /* What has to happen on the way. */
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
    name: "a page whose room changes while it is hidden is shown again",
    setup: ONE_PAGE,
    script: script(SMALL, [LARGE], [
      settle,
      hide(A),
      room(A, MIDDLE),
      show(A),
      up(A),
      settle,
      tap(A),
      settle,
    ]),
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
  },
  {
    name: "a tap while the terminal briefly has the room's size and another is on its way",
    setup: ONE_PAGE,
    script: script(SMALL, [LARGE], [...requestsWhileTheRoomGoesBackAndForth, tap(A), wait(260)]),
  },
  {
    name: "a key typed on one page crosses the other page's request",
    setup: TWO_PAGES,
    script: script(SMALL, [SMALL, LARGE], [settle, tap(A), settle, type(A), tap(B), up(B), up(A)]),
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
  },
  {
    name: "several requests are on their way while the room goes back and forth",
    setup: ONE_PAGE,
    script: script(SMALL, [LARGE], [...requestsWhileTheRoomGoesBackAndForth, wait(260)]),
  },
  {
    name: "a focus change crosses a request of the only page",
    ...fromPages("one2", 146024),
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
    shows: /owner and size: desktop 3 80x24 -> desktop 3 100x30/,
  },
  {
    name: "a room change of one page finds an equal size the other page asked for",
    ...fromPages("two1", 18144),
  },
  {
    name: "a key typed on a page that was hidden crosses the other page's request",
    ...fromPages("two4", 131672),
  },
  {
    name: "a connection owns the size until it is closed after its page went",
    setup: BOTH_WITH_DESKTOP,
    script: script(SMALL, [LARGE, MIDDLE], [
      settle,
      tap(A),
      settle,
      stall(true),
      type(A),
      { do: "drop", page: A, noticed: false, back: false },
      wait(3100),
      stall(false),
    ]),
    shows:
      /drop A[^]*wait ms 3100[^]*handles A#1's close\n +owner and size: A#1 120x40 -> nobody 120x40\n(?![^]*owner and size[^]*-- B is shown)/,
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
      ...times(4, down(A)),
      wait(260),
      up(A),
    ]),
    shows: /relay A#3 takes take[^]*handles A#1's close[^]*relay A#3 writes take/,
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
    name: "a session host that hangs holds a later request back until it goes on",
    setup: ONE_PAGE,
    script: script(SMALL, [LARGE], [
      settle,
      stall(true),
      room(A, MIDDLE),
      wait(260),
      joined,
      wait(ANSWER_LIMIT_MS),
      joined,
      room(A, SMALL),
      wait(260),
      joined,
      wait(ANSWER_LIMIT_MS),
      joined,
      stall(false),
    ]),
    shows:
      /answered 2 not yet\n[^]*relay A#1 takes keep 80x24 \(3\)\n(?:(?!relay A#1 writes)[^])*answered 3 not yet\n(?:(?!relay A#1 writes)[^])*stall on false\n[^]*relay A#1 writes take 80x24\n[^]*answered 3 applied/,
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
    setup: { ...WITH_DESKTOP, host: "mute" },
    script: script(SMALL, [LARGE], [settle, room(A, MIDDLE)]),
    shows: /handles A#1's confirm\n(?![^]*reads handled)[^]*owner you, 100x30, answered 2 applied/,
  },
  {
    name: "a session host that says it confirms and never does is not waited for",
    setup: { ...BOTH_WITH_DESKTOP, host: "claims" },
    script: script(SMALL, [LARGE, SMALL], [
      joined,
      wait(260),
      ...move(A, "up", "write", "write", "write", "host", "host"),
      ...move(B, "up", "write", "write", "write", "host", "host"),
      { do: "resend", page: A },
      joined,
      wait(1000),
      room(A, MIDDLE),
      tap(A),
      joined,
      wait(ANSWER_LIMIT_MS - 1000),
      joined,
      stall(false),
    ]),
    shows:
      /A sends take 100x30 \(3\)[^]*owner page, 80x24, answered 3 not yet\n[^]*owner you, 100x30, answered 3 applied\n[^]*stall/,
  },
  {
    name: "a session host does a request after the limit and a desktop terminal takes the size",
    setup: WITH_DESKTOP,
    script: script(LARGE, [LARGE], [
      joined,
      wait(260),
      stall(true),
      joined,
      wait(ANSWER_LIMIT_MS),
      stall(false),
      joined,
      { do: "desktop", act: "type", desktop: 0 },
    ]),
    shows:
      /answered 1 not yet\n[^]*owner you, 120x40, answered 1 applied\n[^]*type[^]*owner none, 120x40, answered 1 refused\n/,
  },
  {
    name: "a session host that confirms nothing is asked for a size that the page has already",
    setup: { ...BOTH_WITH_DESKTOP, host: "mute" },
    script: script(SMALL, [LARGE, SMALL], [
      settle,
      tap(A),
      settle,
      { do: "resend", page: A },
      settle,
      tap(B),
    ]),
    shows:
      /resend A\n[^]*A sends take 120x40 \((\d+)\)[^]*\(3000 ms pass\)\n  A gets fact \d+: owner you, 120x40, answered \1 applied\n[^]*used B[^]*A gets fact \d+: owner page, 80x24, answered \1 refused\n/,
  },
  {
    name: "a request confirmed after the screen was sent again without a trace of it stays open",
    setup: BOTH_WITH_DESKTOP,
    script: script(SMALL, [LARGE, SMALL], [
      joined,
      wait(260),
      ...move(A, "up", "write", "write", "host", "host"),
      ...move(B, "up", "write", "write", "host", "host"),
      { do: "resend", page: A },
      ...move(A, "write", "host"),
      joined,
    ]),
    shows:
      /owner and size: A#1 120x40 -> B#2 80x24\n(?:(?!owner and size)[^])*A gets fact \d+: owner page, 80x24, answered 1 not yet\n(?:(?!owner and size)[^])*A sends take 120x40 \(2\)[^]*answered 2 applied/,
  },
  {
    name: "a request whose connection was away at its limit stays open until the page asks again",
    setup: ONE_PAGE,
    script: script(SMALL, [LARGE], [
      settle,
      stall(true),
      room(A, MIDDLE),
      wait(260),
      joined,
      { do: "lose", page: A },
      joined,
      wait(ANSWER_LIMIT_MS),
      stall(false),
      joined,
    ]),
    shows:
      /sends keep 100x30 \(2\)[^]*reads lost[^]*stall on false[^]*gets fact \d+: owner none, 120x40, answered 2 not yet\n(?:(?!owner and size)[^])*A sends take 100x30 \(3\)[^]*answered 3 applied/,
  },
  {
    name: "a session host that confirms nothing may leave a request without an outcome",
    setup: { ...BOTH_WITH_DESKTOP, host: "mute" },
    script: script(SMALL, [LARGE, SMALL], [
      settle,
      tap(A),
      settle,
      { do: "resend", page: A },
      joined,
      wait(260),
      up(A),
      tap(B),
      ...move(B, "up", "write", "host"),
    ]),
    shows:
      /owner and size: A#1 120x40 -> B#2 80x24\n(?:(?!owner and size)[^])*A gets fact \d+: owner page, 80x24, answered \d+ not yet\n-- A is shown/,
  },
  {
    name: "the first request to a session host that confirms tells owner and size in one fact",
    setup: WITH_DESKTOP,
    script: script(SMALL, [LARGE], [settle]),
    shows: /^(?![^]*owner you, 80x24)[^]*owner none, 80x24[^]*owner you, 120x40/,
  },
  {
    name: "a desktop terminal takes the size right after a page did",
    setup: WITH_DESKTOP,
    script: script(SMALL, [LARGE], [
      joined,
      wait(260),
      ...move(A, "up", "write", "write", "host", "host"),
      { do: "desktop", act: "type", desktop: 0 },
    ]),
    shows: /A gets fact \d+: owner none, 80x24, answered 1 refused/,
  },
  {
    name: "a page that has the size by its older request is not told so of one that was not written",
    setup: WITH_OLD_FRAMES,
    script: script(SMALL, [LARGE], [
      joined,
      wait(260),
      ...move(A, "up", "write"),
      { do: "rejoin", page: A },
      leave(A),
      ...move(A, "up"),
    ]),
    shows:
      /takes take 120x40 \(1\)\n(?:(?!answered 1 applied)[^])*owner you, 120x40, answered 0 applied\n(?:(?!answered 1 applied)[^])*writes take 120x40\n[^]*answered 1 applied\n[^]*-- A is shown/,
  },
  ...([undefined, "mute"] as const).map((host) => ({
    name: `a page that has the size is not told so at the limit of a take that was not written: ${host ?? "confirms"}`,
    setup: { ...WITH_DESKTOP, host },
    script: script(SMALL, [LARGE], [
      settle,
      { do: "resend", page: A },
      joined,
      wait(260),
      ...move(A, "up"),
      wait(ANSWER_LIMIT_MS),
      ...move(A, "down"),
      joined,
    ]),
    shows:
      /takes take 120x40 \((\d+)\)\n(?:(?!relay A#1 writes)[^])*owner you, 120x40, answered \1 not yet\n[^]*relay A#1 writes take 120x40\n[^]*owner you, 120x40, answered \1 applied\n[^]*-- A is shown/,
  })),
  ...(["lose", "rejoin"] as const).map((fault) => ({
    name: `a page that was left does not take the size back from the other when it comes back: ${fault}`,
    setup: TWO_PAGES,
    script: script(SMALL, [LARGE, MIDDLE], [
      settle,
      tap(A),
      settle,
      leave(A),
      tap(B),
      settle,
      { do: fault, page: A },
      settle,
    ]),
    shows:
      /owner and size: A#1 120x40 -> B#2 100x30\n(?:(?!owner and size)[^])*(?:lose|rejoin) A\n(?:(?!owner and size)[^])*gets reset\n(?:(?!owner and size)[^])*-- A is shown/,
  })),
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
  ["allshell", 864037, "the connection that read the size last is gone"],
  ["mute", 66760, "typing makes the owner before a host that confirms nothing does the request"],
  ["alone", 255, "a request is granted on a connection that is replaced"],
  ["alone", 2448, "the screen is sent again twice within one round trip"],
  ["all", 936, "a request is confirmed before the screen that is sent again is read"],
  ["allshell", 5771, "the screen is sent again with a request on its way"],
  ["mute", 4, "a page that has the size asks for it again and loses it later"],
  ["mute", 483454, "a page that has the size loses it before the limit of its next request"],
  ["page", 2080, "a session host does a request only after the limit"],
  ["alone", 14601, "a request follows one whose outcome is left unknown"],
  ["oldpage", 2339081, "a request is so already while the outcome of the one before is unknown"],
  ["oldpage", 1085996, "a request follows one whose outcome is left unknown, beside an old page"],
  ["allshell", 47705, "a request follows one whose outcome is left unknown, between two pages"],
  ["mute", 2716, "a page loses a size that it had when it asked, long after its request"],
  ["claims", 2716, "a page loses a size that it had when it asked, long after its request"],
  ["oldframes", 343, "a page has the size by an older request while its next is not written"],
  ["oldframes", 393, "the same, and its connection ends with that request"],
  ["rejoin", 3374, "a page is left while its take is not written, before its connection ends"],
  ["lost", 5733, "a page is left while its take is not written, before the session host is lost"],
];

describe("a page that is told what became of its requests", () => {
  test.each([...SESSION_SETUPS])("every viewer agrees for every seed of %s", (key, setup) => {
    for (let seed = 1; seed <= SEEDS; seed++) {
      const failure = failureOf(runSession(ARBITER, setup, sessionScript(seed, setup)));
      if (failure) assert.fail(explainSession(ARBITER, key, seed));
    }
  });

  test("never asks with fit or the release that carries no number", () => {
    for (let seed = 1; seed <= SEEDS / 5; seed++) {
      const setup = SESSION_SETUPS.get("all")!;
      const { log } = play(ARBITER, setup, sessionScript(seed, setup));
      assert.doesNotMatch(log, /[AB] sends (fit|release)( \d+x\d+)?$/m);
    }
  });

  test.each([...PAGES_SETUPS.keys()])("every viewer agrees for every seed of %s", (key) => {
    for (let seed = 1; seed <= SEEDS; seed++) {
      const { setup, script } = fromPages(key, seed);
      if (failureOf(runSession(ARBITER, setup, script)))
        assert.fail(explain(ARBITER, `${key} seed ${seed}`, setup, script));
    }
  });

  test.each(CASES)("every viewer agrees after: $name", ({ setup, script, shows }) => {
    const { log, ...result } = play(ARBITER, setup, script);
    assert.equal(failureOf(result), null, log);
    if (shows) assert.match(log, shows);
  });

  test.each(TOLD)("$name", ({ setup, script, shows }) => {
    const { log, ...result } = play(ARBITER, setup, script);
    assert.equal(failureOf(result), null, log);
    assert.match(log, shows);
  });

  test.each(RARE)("every viewer agrees for %s seed %i: %s", (key, seed) => {
    const setup = SESSION_SETUPS.get(key)!;
    if (failureOf(runSession(ARBITER, setup, sessionScript(seed, setup))))
      assert.fail(explainSession(ARBITER, key, seed));
  });
});

describe("a page that was loaded before pages kept the size", () => {
  const between = (log: string, from: string, to: string) =>
    log.slice(log.indexOf(from), log.indexOf(to));

  test.each([ONE_PAGE, WITH_DESKTOP, TWO_PAGES])(
    "changes neither owner nor size with a numbered release: $name",
    (setup) => {
      const steps = [settle, tap(A), settle, hide(A), settle, show(A), settle];
      const { log, ...result } = play(PAGES_GIVE_UP, setup, script(SMALL, [LARGE, MIDDLE], steps));
      assert.equal(failureOf(result), null, log);
      const hidden = between(log, "visible A on false", "visible A on true");
      assert.match(
        hidden,
        /A sends release 120x40 \((\d+)\)[^]*owner you, 120x40, answered \1 refused/,
      );
      assert.doesNotMatch(hidden, /owner and size|host handles/);
      assert.match(log, /A is shown and tapped/);
    },
  );

  test("is told that its release is applied when it does not own the size", () => {
    const steps = [settle, tap(A), settle, tap(B), settle, hide(A), settle];
    const { log, ...result } = play(
      PAGES_GIVE_UP,
      TWO_PAGES,
      script(SMALL, [LARGE, MIDDLE], steps),
    );
    assert.equal(failureOf(result), null, log);
    const hidden = between(log, "visible A on false", "-- A is shown");
    assert.match(
      hidden,
      /A sends release 120x40 \((\d+)\)[^]*owner page, 100x30, answered \1 applied/,
    );
    assert.doesNotMatch(hidden, /owner and size|host handles/);
  });

  test("gives the size up with a release without a number, and its next fit is answered", () => {
    const setup = { ...TWO_PAGES, oldPage: true };
    const steps = [settle, tap(B), settle, hide(B), settle, show(B), tap(B), settle];
    const { log, ...result } = play(ARBITER, setup, script(SMALL, [LARGE, MIDDLE], steps));
    assert.equal(failureOf(result), null, log);
    assert.match(
      log,
      /B sends release\n[^]*handles B#2's release\n +owner and size: B#2 100x30 -> nobody 100x30\n[^]*B gets responder false\n[^]*B sends fit 100x30\n[^]*owner and size: nobody 100x30 -> B#2 100x30\n[^]*B gets responder true\n/,
    );
  });
});

/* The relays of a server that is replaced with each restart, in turn by the next of `versions`. */
const replacedBy = (...versions: Rules[]): Rules => {
  let started = 0;
  return { ...versions[0], server: () => versions[started++ % versions.length].server() };
};

const RESTARTED: SessionStep[] = [settle, room(A, MIDDLE), settle, { do: "restart" }, settle];

describe("a page whose server tells it nothing about its requests", () => {
  test.each(["turns1", "turns2"])("settles for every seed of %s", (key) => {
    for (let seed = 1; seed <= SEEDS; seed++) {
      const { setup, script } = fromPages(key, seed);
      if (failureOf(runSession(TELLS_NOTHING, setup, script)))
        assert.fail(explain(TELLS_NOTHING, `${key} seed ${seed}`, setup, script));
    }
  });

  test("takes the size with fit after a server that told it", () => {
    const steps = [...RESTARTED, room(A, SMALL), settle];
    const { log, ...result } = play(
      replacedBy(ARBITER, TELLS_NOTHING),
      ONE_PAGE,
      script(SMALL, [LARGE], steps),
    );
    assert.equal(failureOf(result), null, log);
    const [before, after] = log.split("restart\n");
    assert.match(before, /A sends take 120x40 \(1\)[^]*A sends keep 100x30 \(2\)/);
    assert.doesNotMatch(before, /A sends (fit|release)/);
    assert.match(after, /A sends fit 100x30[^]*A gets responder true[^]*A sends fit 80x24/);
    assert.doesNotMatch(after, /A sends (take|keep)/);
  });

  test("is told again once a server that can tell it takes its place", () => {
    const steps = [...RESTARTED, room(A, SMALL), settle];
    const { log, ...result } = play(
      replacedBy(TELLS_NOTHING, ARBITER),
      ONE_PAGE,
      script(SMALL, [LARGE], steps),
    );
    assert.equal(failureOf(result), null, log);
    const [before, after] = log.split("restart\n");
    assert.match(before, /A sends fit 120x40[^]*A sends fit 100x30/);
    assert.doesNotMatch(before, /A sends (take|keep)/);
    assert.match(after, /A sends take 100x30 \(1\)[^]*A sends keep 80x24 \(2\)/);
    assert.doesNotMatch(after, /A sends (fit|release)/);
  });
});
