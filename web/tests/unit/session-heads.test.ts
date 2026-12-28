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
  assert.strictEqual(readBarTitle()?.label, "Ending…");
});

test("the bar names the state of a session that is idle or over", async () => {
  const { Board } = await loaded("phone");
  const { readBarTitle } = await import("../../src/components/phone-bar.tsx");
  Board.sessions.value = [{ ...ending, ending: undefined }];
  assert.strictEqual(readBarTitle()?.label, "Idle");
  Board.sessions.value = [
    {
      id: "a",
      displayedTitle: "a",
      live: false,
      unreadable: "The server could not read it.",
      items: [],
    },
  ];
  assert.strictEqual(readBarTitle()?.label, "Ended");
});

test("the header says that the session is ending in each of its forms", async () => {
  const { Layout } = await loaded("desk");
  const { readHeader } =
    await import("../../src/components/session-header.tsx");
  const contentIn = (header: "full" | "line") => {
    Layout.parts.value = {
      header,
      bar: false,
      frame: true,
      keyRow: false,
      messageBox: true,
      messageGrows: "focus-or-text",
      form: "block",
    };
    return readHeader(ending).content;
  };
  const full = contentIn("full");
  assert.strictEqual(full?.form === "full" && full.state.headerText, "Ending…");
  const line = contentIn("line");
  assert.strictEqual(line?.form === "line" && line.ending, true);
});

test("the Overview of a starting session says so where it stands beside the terminal", async () => {
  await loaded("desk");
  const { readPageState } =
    await import("../../src/components/page-states.tsx");
  assert.strictEqual(readPageState(starting), "starting");
  assert.strictEqual(readPageState(ending), null);
});
