/* Which session is on screen after the page has read its address. */

import assert from "node:assert";
import { afterEach, beforeEach, describe, test, vi } from "vitest";

import type { Arrangement } from "../../src/rules/page-layout.ts";

beforeEach(() => vi.resetModules());
afterEach(() => {
  vi.unstubAllGlobals();
  vi.doUnmock("../../src/page.tsx");
  vi.doUnmock("../../src/redraw.ts");
  vi.doUnmock("../../src/terminal.ts");
});

/* The module on a page at `hash` that has read a board with the sessions `a` and `b`, of which `b`
   was last seen in the Control view. */
async function loaded(arrangement: Arrangement, hash = "") {
  const stored = new Map([
    ["agent-board.views", JSON.stringify({ b: "control" })],
  ]);
  const location = { pathname: "/", search: "", hash };
  vi.stubGlobal("window", {
    localStorage: {
      getItem: (key: string) => stored.get(key) ?? null,
      setItem: (key: string, value: string) => void stored.set(key, value),
      removeItem: (key: string) => void stored.delete(key),
    },
    addEventListener: () => {},
  });
  vi.stubGlobal("location", location);
  vi.stubGlobal("history", {
    replaceState: (_state: unknown, _title: string, address: string) => {
      const fragment = address.indexOf("#");
      location.hash = fragment < 0 ? "" : address.slice(fragment);
    },
  });
  vi.doMock("../../src/page.tsx", () => ({ setNote: () => {} }));
  vi.doMock("../../src/redraw.ts", () => ({
    redraw: () => {},
    requestRedraw: () => {},
  }));
  vi.doMock("../../src/terminal.ts", () => ({
    handOverTerminal: () => {},
    resumeTerminal: () => {},
    showTerminalState: () => {},
    terminalConnection: () => null,
  }));
  const { chooseSession, followSession } =
    await import("../../src/selected-session.ts");
  const Board = await import("../../src/stores/board.ts");
  const Layout = await import("../../src/stores/layout.ts");
  const Selection = await import("../../src/stores/selection.ts");
  Layout.arrangement.value = arrangement;
  Board.phase.value = "ready";
  Board.sessions.value = ["a", "b"].map((id) => ({
    id,
    needsYou: 0,
    live: true,
    controllable: true,
    items: [],
  }));
  const onScreen = () => ({
    sid: Selection.sid.value,
    view: Selection.view.value,
    hash: location.hash,
  });
  return { chooseSession, followSession, onScreen, location, Board, Selection };
}

const LIST = { sid: null, view: "overview", hash: "" };

describe("with one pane in sight", () => {
  test("an address without a session is the sessions list", async () => {
    const { chooseSession, onScreen } = await loaded("phone");
    chooseSession();
    assert.deepStrictEqual(onScreen(), LIST);
  });

  test("an address that loses its session leads from the session to the list", async () => {
    const page = await loaded("phone", "#b");
    page.chooseSession();
    page.location.hash = "";
    page.chooseSession();
    assert.deepStrictEqual(page.onScreen(), LIST);
  });

  test("an address of a session the board does not have leads to the list and is cleared", async () => {
    const { chooseSession, onScreen } = await loaded("phone", "#gone");
    chooseSession();
    assert.deepStrictEqual(onScreen(), LIST);
  });

  test("a session that goes on under another id does not take the list off the screen", async () => {
    const page = await loaded("phone");
    page.chooseSession();
    page.Board.moved.value = { old: "a" };
    page.followSession(true);
    page.chooseSession();
    assert.deepStrictEqual(page.onScreen(), LIST);
  });
});

describe.each(["narrow", "desk"] as const)(
  "with the list beside the session, as %s",
  (arrangement) => {
    test("an address without a session opens the first one in its remembered view", async () => {
      const { chooseSession, onScreen, Board } = await loaded(arrangement);
      Board.sessions.value = [...Board.sessions.value].reverse();
      chooseSession();
      assert.deepStrictEqual(onScreen(), {
        sid: "b",
        view: "control",
        hash: "#b/control",
      });
    });

    test("an address without a session leaves the one on screen", async () => {
      const { chooseSession, onScreen, Selection } = await loaded(arrangement);
      Selection.sid.value = "b";
      chooseSession();
      assert.strictEqual(onScreen().sid, "b");
    });

    test("an address of a session the board does not have opens the first one", async () => {
      const { chooseSession, onScreen } = await loaded(arrangement, "#gone");
      chooseSession();
      assert.deepStrictEqual(onScreen(), {
        sid: "a",
        view: "overview",
        hash: "#a",
      });
    });
  },
);

test.each(["phone", "narrow", "desk"] as const)(
  "the session and the view in the address win over what is remembered, as %s",
  async (arrangement) => {
    const { chooseSession, onScreen } = await loaded(arrangement, "#b");
    chooseSession();
    assert.deepStrictEqual(onScreen(), {
      sid: "b",
      view: "overview",
      hash: "#b",
    });
  },
);
