/* Which session is on screen after the page has read its address. */

import assert from "node:assert";
import { afterEach, beforeEach, describe, test, vi } from "vitest";

import type { Arrangement } from "../../src/rules/page-layout.ts";

beforeEach(() => vi.resetModules());
afterEach(() => {
  vi.unstubAllGlobals();
  vi.doUnmock("../../src/deploys-reading.ts");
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
  const readDeploys = vi.fn(async () => {});
  vi.doMock("../../src/deploys-reading.ts", () => ({ readDeploys }));
  const {
    addressWhatIsShown,
    chooseOnKeptBoard,
    chooseSession,
    followSession,
    leaveLostPlace,
  } = await import("../../src/selected-session.ts");
  const Board = await import("../../src/stores/board.ts");
  const Deploys = await import("../../src/stores/deploys.ts");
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
    place: Selection.place.value,
    hash: location.hash,
  });
  return {
    addressWhatIsShown,
    chooseOnKeptBoard,
    chooseSession,
    followSession,
    leaveLostPlace,
    onScreen,
    location,
    stored,
    readDeploys,
    Board,
    Deploys,
    Selection,
  };
}

const LIST = { sid: null, place: "items", hash: "" };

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

describe("with the list beside the session", () => {
  test("an address without a session opens the first one at its remembered place", async () => {
    const { chooseSession, onScreen, Board } = await loaded("desk");
    Board.sessions.value = [...Board.sessions.value].reverse();
    chooseSession();
    assert.deepStrictEqual(onScreen(), {
      sid: "b",
      place: "control",
      hash: "#b/control",
    });
  });

  test("an address without a session leaves the one on screen", async () => {
    const { chooseSession, onScreen, Selection } = await loaded("desk");
    Selection.sid.value = "b";
    chooseSession();
    assert.strictEqual(onScreen().sid, "b");
  });

  test("an address of a session the board does not have opens the first one", async () => {
    const { chooseSession, onScreen } = await loaded("desk", "#gone");
    chooseSession();
    assert.deepStrictEqual(onScreen(), {
      sid: "a",
      place: "items",
      hash: "#a",
    });
  });
});

describe("on the kept board", () => {
  for (const arrangement of ["desk", "phone"] as const)
    for (const [hash, entry] of [
      ["#deploys", null],
      ["#deploys/ferry-41", "ferry-41"],
    ] as const)
      test(`the address ${hash} shows the deploys on a ${arrangement} and reads no queue`, async () => {
        const page = await loaded(arrangement, hash);
        page.Board.phase.value = "kept";
        const before = new Map(page.stored);
        page.chooseOnKeptBoard();
        assert.strictEqual(page.Deploys.chosen.value, true);
        assert.strictEqual(page.Deploys.opened.value, entry);
        assert.deepStrictEqual(page.onScreen(), {
          sid: null,
          place: "items",
          hash,
        });
        assert.deepStrictEqual(page.stored, before);
        assert.strictEqual(page.readDeploys.mock.calls.length, 0);
      });

  test("deploys on screen stay beside the list without an address, which the first read gives them", async () => {
    const page = await loaded("desk", "#deploys");
    page.Board.phase.value = "kept";
    page.chooseOnKeptBoard();
    page.location.hash = "";
    page.chooseOnKeptBoard();
    assert.strictEqual(page.Deploys.chosen.value, true);
    assert.deepStrictEqual(page.onScreen(), LIST);

    page.Board.phase.value = "ready";
    page.chooseSession();
    page.addressWhatIsShown();
    assert.strictEqual(page.Deploys.chosen.value, true);
    assert.strictEqual(page.location.hash, "#deploys");
  });

  test("on a phone an address without deploys leads from them to the list", async () => {
    const page = await loaded("phone", "#deploys");
    page.Board.phase.value = "kept";
    page.chooseOnKeptBoard();
    page.location.hash = "";
    page.chooseOnKeptBoard();
    assert.strictEqual(page.Deploys.chosen.value, false);
  });
});

test("the queue is read as the deploys come on screen, but not while the host is away", async () => {
  const page = await loaded("desk", "#deploys");
  page.chooseSession();
  assert.strictEqual(page.readDeploys.mock.calls.length, 1);

  page.location.hash = "#a";
  page.chooseSession();
  page.Board.offline.value = true;
  page.location.hash = "#deploys";
  page.chooseSession();
  assert.strictEqual(page.Deploys.chosen.value, true);
  assert.strictEqual(page.readDeploys.mock.calls.length, 1);
});

describe("a place that the session does not have", () => {
  test("leads to its items, in the address as well", async () => {
    const page = await loaded("phone", "#a/initiative");
    page.chooseSession();
    page.leaveLostPlace();
    assert.deepStrictEqual(page.onScreen(), {
      sid: "a",
      place: "items",
      hash: "#a",
    });
  });

  test("is left when the session loses it while it is open", async () => {
    const page = await loaded("phone", "#b/control");
    page.chooseSession();
    page.leaveLostPlace();
    assert.strictEqual(page.onScreen().place, "control");
    page.Board.sessions.value = page.Board.sessions.value.map((session) => ({
      ...session,
      controllable: false,
    }));
    page.leaveLostPlace();
    assert.deepStrictEqual(page.onScreen(), {
      sid: "b",
      place: "items",
      hash: "#b",
    });
  });
});

test.each(["phone", "desk"] as const)(
  "the session and the place in the address win over what is remembered, as %s",
  async (arrangement) => {
    const { chooseSession, onScreen } = await loaded(arrangement, "#b");
    chooseSession();
    assert.deepStrictEqual(onScreen(), {
      sid: "b",
      place: "items",
      hash: "#b",
    });
  },
);
