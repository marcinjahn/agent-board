/* What names the session on screen: the bar of a phone, and the header elsewhere. */

import assert from "node:assert";
import { afterEach, beforeEach, test, vi } from "vitest";

import type {
  InitiativeSummary,
  Pause,
  Session,
  SessionControls,
} from "../../src/payloads.ts";
import type { Arrangement } from "../../src/rules/page-layout.ts";

beforeEach(() => vi.resetModules());
afterEach(() => {
  vi.unstubAllGlobals();
  vi.doUnmock("../../src/components/place-tabs.tsx");
  vi.doUnmock("../../src/session-pausing.ts");
});

const starting = {
  id: "starting:new",
  displayedTitle: "new",
  starting: true,
  live: true,
  controllable: true,
  directory: "/work",
} as const;

const ending: Session = {
  id: "a",
  needsYou: 0,
  live: true,
  controllable: true,
  items: [],
  ending: { state: "ending" },
};

/* The page drawn as `arrangement`, whose board has a session that is ending and a starting one. */
async function loaded(arrangement: Arrangement) {
  vi.stubGlobal("document", {
    querySelector: () => ({ getAttribute: () => arrangement }),
  });
  vi.doMock("../../src/components/place-tabs.tsx", () => ({
    PlaceTabs: () => null,
  }));
  vi.doMock("../../src/session-pausing.ts", () => ({
    resumeSession: async () => {},
  }));
  const Board = await import("../../src/stores/board.ts");
  const Layout = await import("../../src/stores/layout.ts");
  const Selection = await import("../../src/stores/selection.ts");
  Board.phase.value = "ready";
  Board.sessions.value = [ending];
  Board.starting.value = [starting];
  Layout.arrangement.value = arrangement;
  Selection.sid.value = "a";
  return { Board, Layout };
}

test("the bar says that the session is ending", async () => {
  await loaded("phone");
  const { readBarTitle } = await import("../../src/components/phone-bar.tsx");
  assert.deepStrictEqual(readBarTitle()?.label, { text: "Ending…" });
});

test("the bar gives the time since a working session was last heard of as a time, to be worded where it is drawn", async () => {
  const { Board } = await loaded("phone");
  const { readBarTitle } = await import("../../src/components/phone-bar.tsx");
  const heard = "2026-01-01T10:00:00.000Z";
  Board.sessions.value = [
    {
      ...ending,
      ending: undefined,
      updatedAt: heard,
      derivedState: { state: "working", since: "2026-01-01T09:00:00.000Z" },
    },
  ];
  assert.deepStrictEqual(readBarTitle()?.label, {
    text: "Working, no word",
    since: heard,
  });
});

test("the bar names the state of a session that is idle or over", async () => {
  const { Board } = await loaded("phone");
  const { readBarTitle } = await import("../../src/components/phone-bar.tsx");
  Board.sessions.value = [{ ...ending, ending: undefined }];
  assert.deepStrictEqual(readBarTitle()?.label, { text: "Idle" });
  Board.sessions.value = [
    {
      id: "a",
      displayedTitle: "a",
      live: false,
      unreadable: "The server could not read it.",
      items: [],
    },
  ];
  assert.deepStrictEqual(readBarTitle()?.label, { text: "Ended" });
});

const WORKING_WITH_A_QUESTION: Session = {
  ...ending,
  ending: undefined,
  needsYou: 1,
  updatedAt: new Date().toISOString(),
  derivedState: { state: "working", since: "2026-01-01T09:00:00.000Z" },
};
const AT_WORK = { drawing: "disc", tone: "accent", working: true };

test("the bar marks a session that works as working, whatever else waits in it", async () => {
  const { Board } = await loaded("phone");
  const { readBarTitle } = await import("../../src/components/phone-bar.tsx");
  Board.sessions.value = [WORKING_WITH_A_QUESTION];
  assert.deepStrictEqual(readBarTitle()?.mark, AT_WORK);
});

test("the bar has the tag of a tagged session, and none for another", async () => {
  const { Board } = await loaded("phone");
  const { readBarTitle } = await import("../../src/components/phone-bar.tsx");
  assert.strictEqual(readBarTitle()?.tag, null);
  Board.sessions.value = [{ ...ending, tag: "teal" }];
  assert.strictEqual(readBarTitle()?.tag, "teal");
});

/* What the header holds beside the terminal. */
const DESK_PARTS = {
  header: "full",
  bar: false,
  frame: true,
  keyRow: false,
  messageBox: true,
  messageGrows: "focus-or-text",
  form: "block",
} as const;

async function headerOf(session: Session) {
  const { Layout } = await loaded("desk");
  const { readHeader } =
    await import("../../src/components/session-header.tsx");
  Layout.parts.value = DESK_PARTS;
  const { content } = readHeader(session);
  return content?.form === "full" ? content : null;
}

test("the header says that the session is ending", async () => {
  const header = await headerOf(ending);
  assert.strictEqual(header?.state.headerText, "Ending…");
});

test("the header marks a session that works as working, whatever else waits in it", async () => {
  const header = await headerOf(WORKING_WITH_A_QUESTION);
  assert.deepStrictEqual(header?.mark, AT_WORK);
});

test("the header has the tag of a tagged session, and none for another", async () => {
  assert.strictEqual((await headerOf({ ...ending, tag: "teal" }))?.tag, "teal");
  assert.strictEqual((await headerOf(ending))?.tag, null);
});

test("side by side the header says why a session has no terminal, and nothing for one that has", async () => {
  const without = await headerOf({ ...ending, controllable: false });
  assert.ok(without?.noTerminal);
  assert.strictEqual((await headerOf(ending))?.noTerminal, "");
});

const live: Session = { ...ending, ending: undefined };
const over: Session = { ...live, live: false };
const ASKED = "2026-01-01T10:00:00.000Z";
const paused: Pause = {
  state: "paused",
  forced: false,
  words: "Paused",
  askedAt: ASKED,
  pausedAt: new Date().toISOString(),
};
const RESUMING = { name: null, words: "Resuming…" };

/* What the header says of the session where the server gives these controls. */
async function standingOf(session: Session, can?: SessionControls) {
  const header = await headerOf(session);
  assert.ok(header);
  const Controls = await import("../../src/stores/session-controls.ts");
  Controls.controls.value = can ? { a: can } : {};
  const { readHeader } =
    await import("../../src/components/session-header.tsx");
  const { content } = readHeader(session);
  assert.ok(content?.form === "full");
  const { standing, noTerminal } = content;
  return {
    ...standing,
    noTerminal,
    words: standing.parts.map(({ text }) => text).join(" | "),
  };
}

const PAUSABLE: SessionControls = { pausable: true };
const RESUMABLE: SessionControls = { pausable: false, resumable: true };

test("the header of a paused session says since when, with a button to resume it", async () => {
  const standing = await standingOf({ ...live, pause: paused }, PAUSABLE);
  assert.match(standing.words, /^Paused since \d{1,2}:\d{2}$/);
  assert.strictEqual(standing.resumable, true);
  assert.deepStrictEqual(standing.brief, { text: "Paused" });
});

test("the header of a pausing session has the server's words with their time", async () => {
  const pause: Pause = {
    ...paused,
    state: "pausing",
    words: "Pausing…",
    pausedAt: undefined,
  };
  const standing = await standingOf({ ...live, pause }, PAUSABLE);
  assert.deepStrictEqual(standing.parts, [{ text: "Pausing…", since: ASKED }]);
  assert.strictEqual(standing.resumable, true);
});

test("the header counts the background tasks that still run in a paused session", async () => {
  const pause: Pause = { ...paused, backgroundRunning: 2 };
  const standing = await standingOf({ ...live, pause }, PAUSABLE);
  assert.match(standing.words, / \| 2 background tasks still run$/);
});

test("the header of a session whose start is under way has no button and does not call it ended", async () => {
  const standing = await standingOf({ ...over, resuming: RESUMING }, RESUMABLE);
  assert.deepStrictEqual(standing.parts, [{ text: "Resuming…" }]);
  assert.strictEqual(standing.resumable, false);
  assert.strictEqual(standing.noTerminal, "");
  assert.deepStrictEqual(standing.brief, { text: "Resuming…" });
});

test("the header says why a start failed, once, and offers it again", async () => {
  const words = "Could not be resumed: the directory is locked";
  const resumeFailed = { reason: "the directory is locked", words };
  const standing = await standingOf({ ...over, resumeFailed }, RESUMABLE);
  assert.strictEqual(standing.words, words);
  assert.strictEqual(standing.resumable, true);
});

test("the header of an ended session offers to resume it, and does not say twice that it ended", async () => {
  const standing = await standingOf(over, RESUMABLE);
  assert.strictEqual(standing.words, "Session ended");
  assert.strictEqual(standing.resumable, true);
  assert.strictEqual(standing.noTerminal, "");
});

for (const [kind, sentence] of [
  ["running", /still runs/],
  ["no_record", /no record of where/],
  ["directory_gone", /directory is gone: \/work\/atlas/],
  ["no_conversation", /no longer on this PC/],
  ["of a newer server", /cannot be resumed from the board/],
] as const)
  test(`the header says why an ended session cannot be resumed: ${kind}`, async () => {
    const standing = await standingOf(over, {
      pausable: false,
      resumable: false,
      whyNotResumable: kind,
      directory: "/work/atlas",
    });
    assert.match(standing.why, sentence);
    assert.strictEqual(standing.resumable, false);
    assert.strictEqual(standing.idToCopy, kind === "no_record" ? "a" : "");
  });

test("without session controls the header of an ended session is as before", async () => {
  const standing = await standingOf(over);
  assert.strictEqual(standing.words, "Session ended");
  assert.strictEqual(standing.resumable, false);
  assert.strictEqual(standing.noTerminal, "This session has ended.");
});

test("the header notes a refused press and a silence that was not saved", async () => {
  await headerOf(live);
  const Controls = await import("../../src/stores/session-controls.ts");
  Controls.pressOutcomes.value = {
    a: { press: "pause", ok: false, words: "Try again.", standing: "" },
  };
  Controls.silencesFailed.value = {
    a: { words: "Not saved.", noted: null },
  };
  const { readHeader } =
    await import("../../src/components/session-header.tsx");
  const { content } = readHeader(live);
  assert.ok(content?.form === "full");
  assert.deepStrictEqual(content.standing.notes, ["Try again.", "Not saved."]);
});

test("the header and the bar mark a silenced session", async () => {
  const silenced: Session = { ...live, silenced: { since: ASKED } };
  assert.strictEqual((await headerOf(silenced))?.silenced, true);
  assert.strictEqual((await headerOf(live))?.silenced, false);
  const { Board } = await loaded("phone");
  const { readBarTitle } = await import("../../src/components/phone-bar.tsx");
  Board.sessions.value = [silenced];
  assert.strictEqual(readBarTitle()?.silenced, true);
});

const PLAN: InitiativeSummary = {
  slug: "catalogue-migration",
  stamp: "1",
  total: 5,
  counts: { in_progress: 5 },
  groups: { waiting: 2, work: 2, next: 1, completed: 0 },
  current: null,
  currentCount: 0,
  problem: null,
};

/* What the row of tabs in the header is drawn from, null where there is no row. */
async function tabsOf(changes: Partial<Session>) {
  const session: Session = {
    ...live,
    views: ["initiative"],
    ...changes,
  };
  const { Board, Layout } = await loaded("desk");
  const { register, registered } = await import("../../src/views.ts");
  if (!registered().length)
    register((await import("../../src/views/initiative.ts")).default);
  Board.sessions.value = [session];
  Layout.parts.value = DESK_PARTS;
  const { hasPlaceTabs, readHeader } =
    await import("../../src/components/session-header.tsx");
  const header = readHeader(session);
  assert.ok(header.content?.form === "full");
  const { places } = header.content;
  assert.strictEqual(hasPlaceTabs(header), places !== null);
  return places;
}

test("the header has tabs for the places beside the terminal, and none for a single one", async () => {
  const tabs = await tabsOf({ initiative: PLAN });
  assert.deepStrictEqual(tabs?.places, ["items", "initiative"]);
  assert.strictEqual(tabs.current, "items");
  assert.strictEqual(await tabsOf({}), null);
});

test("the tabs have the number of the phases that wait, where the summary can be relied on for it", async () => {
  const { groups, ...ungrouped } = PLAN;
  const problem = { reason: "It could not be read.", since: ASKED };
  for (const [name, initiative, waiting] of [
    ["with groups", PLAN, 2],
    ["without groups", ungrouped, 0],
    ["with a problem", { ...PLAN, problem }, 0],
  ] as const) {
    const tabs = await tabsOf({ initiative });
    assert.strictEqual(tabs?.waitingPhases, waiting, name);
  }
});

test("the tabs of a silenced session are quiet and count the same phases", async () => {
  const tabs = await tabsOf({
    initiative: PLAN,
    silenced: { since: ASKED },
  });
  assert.strictEqual(tabs?.waiting.silenced, true);
  assert.strictEqual(tabs.waitingPhases, 2);
});

test("the Overview of a starting session says so where it stands beside the terminal", async () => {
  await loaded("desk");
  const { readPageState } =
    await import("../../src/components/page-states.tsx");
  assert.strictEqual(readPageState(starting), "starting");
  assert.strictEqual(readPageState(ending), null);
});
