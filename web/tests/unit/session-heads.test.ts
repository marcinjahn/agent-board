/* What names the session on screen: the bar of a phone, and the header elsewhere. */

import assert from "node:assert";
import { afterEach, beforeEach, test, vi } from "vitest";

import type { Session } from "../../src/payloads.ts";
import type { Arrangement } from "../../src/rules/page-layout.ts";

beforeEach(() => vi.resetModules());
afterEach(() => {
  vi.unstubAllGlobals();
  vi.doUnmock("../../src/components/place-switch.tsx");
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
  vi.doMock("../../src/components/place-switch.tsx", () => ({
    PlaceSwitch: () => null,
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
const AT_WORK = { drawing: "disc", tone: "accent" };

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
async function headerOf(session: Session) {
  const { Layout } = await loaded("desk");
  const { readHeader } =
    await import("../../src/components/session-header.tsx");
  Layout.parts.value = {
    header: "full",
    bar: false,
    frame: true,
    keyRow: false,
    messageBox: true,
    messageGrows: "focus-or-text",
    form: "block",
  };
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

test("the Overview of a starting session says so where it stands beside the terminal", async () => {
  await loaded("desk");
  const { readPageState } =
    await import("../../src/components/page-states.tsx");
  assert.strictEqual(readPageState(starting), "starting");
  assert.strictEqual(readPageState(ending), null);
});
