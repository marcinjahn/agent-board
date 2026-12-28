import assert from "node:assert";
import { afterEach, beforeEach, test, vi } from "vitest";

import type { MenuSnapshot } from "../../src/components/session-menu.tsx";
import type { Session } from "../../src/payloads.ts";

const MOCKED = [
  "../../src/page.tsx",
  "../../src/redraw.ts",
  "../../src/place.ts",
  "../../src/control-view.ts",
  "../../src/board-reading.ts",
  "../../src/components/end-control.tsx",
];

beforeEach(() => {
  vi.resetModules();
  vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
});
afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllGlobals();
  for (const module of MOCKED) vi.doUnmock(module);
});

function session(id: string, fields: Partial<Session> = {}): Session {
  return {
    id,
    needsYou: 0,
    live: true,
    controllable: true,
    items: [],
    ...fields,
  };
}

const starting = {
  id: "starting:new",
  displayedTitle: "new",
  starting: true,
  live: true,
  controllable: true,
  directory: "/work",
} as const;

/* The module on a page that has read its board, with `a` on screen. `refreshed` is what happens
   while the board is read again. */
async function loaded(refreshed: () => void = () => {}) {
  let menu: MenuSnapshot | null = null;
  let answer: (response: Response) => void = () => {};
  let fail: (error: Error) => void = () => {};
  vi.stubGlobal("window", {
    setTimeout: (act: () => void, ms: number) => setTimeout(act, ms),
  });
  vi.stubGlobal(
    "fetch",
    () =>
      new Promise<Response>((resolve, reject) => {
        answer = resolve;
        fail = reject;
      }),
  );
  vi.doMock("../../src/page.tsx", () => ({
    drawMenu: (drawn: MenuSnapshot | null) => {
      menu = drawn;
      return true;
    },
    drawControl: () => true,
    drawTogether: (gather: () => unknown) => gather(),
  }));
  vi.doMock("../../src/redraw.ts", () => ({ requestRedraw: () => {} }));
  vi.doMock("../../src/place.ts", () => ({
    keepPlace: (change: () => void) => change(),
  }));
  vi.doMock("../../src/control-view.ts", () => ({
    inputsNow: () => ({ connected: false, sending: false, preparing: false }),
    rescaleTerminalSoon: () => {},
  }));
  vi.doMock("../../src/board-reading.ts", () => ({
    refresh: async () => refreshed(),
  }));
  vi.doMock("../../src/components/end-control.tsx", () => ({
    endControlHasFocus: () => false,
    focusEndControl: () => {},
  }));
  const End = await import("../../src/end-session.ts");
  const Board = await import("../../src/stores/board.ts");
  const Layout = await import("../../src/stores/layout.ts");
  const Selection = await import("../../src/stores/selection.ts");
  Board.phase.value = "ready";
  Board.sessions.value = [
    session("a"),
    session("b"),
    session("over", { live: false }),
    session("apart", { controllable: false }),
  ];
  Board.starting.value = [starting];
  Selection.sid.value = "a";

  /* What the menu holds for the session with this id once it is on screen. */
  function menuOf(sid: string | null): MenuSnapshot | null {
    Selection.sid.value = sid;
    End.drawEndControl();
    return menu;
  }
  /* Ends the session, and gives what has the server answer. */
  function end(sid: string) {
    const ended = End.endSession(sid);
    return async (status: number, body: unknown = {}) => {
      answer(new Response(JSON.stringify(body), { status }));
      await ended;
    };
  }
  /* Ends the session, and gives what has the request fail without an answer. */
  function endUnsent(sid: string) {
    const ended = End.endSession(sid);
    return async () => {
      fail(new TypeError("Failed to fetch"));
      await ended;
    };
  }
  return { ...End, menuOf, end, endUnsent, Board, Layout, Selection };
}

test("the end is offered for the live session on screen in every arrangement", async () => {
  const { menuOf, Layout } = await loaded();
  for (const arrangement of ["phone", "narrow", "desk"] as const) {
    Layout.arrangement.value = arrangement;
    for (const sid of ["a", "starting:new"]) {
      const menu = menuOf(sid);
      assert.strictEqual(menu?.usable, true, `${sid} ${arrangement}`);
      assert.strictEqual(menu?.end?.sid, sid, `${sid} ${arrangement}`);
      assert.strictEqual(menu?.end?.stage, "idle", `${sid} ${arrangement}`);
    }
  }
});

test("the menu of a session without a terminal holds nothing, and without a session there is none", async () => {
  const { menuOf } = await loaded();
  for (const sid of ["over", "apart"])
    assert.deepStrictEqual(menuOf(sid), { sid, usable: false, end: null });
  assert.strictEqual(menuOf(null), null);
});

test("the end is not offered for a starting session that is over", async () => {
  const { menuOf, Selection } = await loaded();
  Selection.startingShown.value = {
    session: starting,
    ended: null,
    over: { line: "The session ended", brief: "Ended" },
    asking: null,
  };
  assert.strictEqual(menuOf("starting:new")?.end, null);
});

test("the question falls back by itself, and with another session on screen", async () => {
  const { menuOf, askToEnd } = await loaded();
  askToEnd("a");
  assert.strictEqual(menuOf("a")?.end?.stage, "confirming");
  await vi.advanceTimersByTimeAsync(5000);
  assert.strictEqual(menuOf("a")?.end?.stage, "idle");

  askToEnd("a");
  assert.strictEqual(menuOf("b")?.end?.stage, "idle");
  assert.strictEqual(menuOf("a")?.end?.stage, "idle");
});

test("a refused end says why until the next try", async () => {
  const { menuOf, end } = await loaded();
  const answer = end("a");
  assert.strictEqual(menuOf("a")?.end?.stage, "ending");
  await answer(500, { error: "no session host" });
  assert.strictEqual(menuOf("a")?.end?.stage, "idle");
  assert.strictEqual(
    menuOf("a")?.end?.reason,
    "Could not end this session: no session host",
  );
  end("a");
  assert.strictEqual(menuOf("a")?.end?.reason, "");
});

test("a refused end says why after the board is drawn again", async () => {
  const { menuOf, end } = await loaded(() => menuOf("a"));
  await end("a")(500, { error: "no session host" });
  assert.strictEqual(menuOf("a")?.end?.stage, "idle");
  assert.strictEqual(
    menuOf("a")?.end?.reason,
    "Could not end this session: no session host",
  );
});

test("a new try begun while the board is read after a refusal stays under way", async () => {
  let tries = 1;
  const { menuOf, end } = await loaded(() => {
    if (tries++ === 1) end("a");
  });
  await end("a")(500, { error: "no session host" });
  assert.strictEqual(menuOf("a")?.end?.stage, "ending");
  assert.strictEqual(menuOf("a")?.end?.reason, "");
});

test("an accepted end is still under way while the board is read", async () => {
  let drawn: string | undefined;
  const { menuOf, end } = await loaded(() => {
    drawn = menuOf("a")?.end?.stage;
  });
  await end("a")(202);
  assert.strictEqual(drawn, "ending");
});

test("a request that fails after its session ended says nothing once the session is resumed", async () => {
  const { menuOf, endUnsent, Board } = await loaded();
  const failToSend = endUnsent("a");
  Board.sessions.value = [session("a", { live: false })];
  await failToSend();
  Board.sessions.value = [session("a")];
  assert.strictEqual(menuOf("a")?.end?.stage, "idle");
  assert.strictEqual(menuOf("a")?.end?.reason, "");
});

test("a refusal that arrives after the session was left is shown on no other session", async () => {
  const { menuOf, end } = await loaded();
  const answer = end("a");
  menuOf("b");
  await answer(500, { error: "no session host" });
  assert.strictEqual(menuOf("b")?.end?.reason, "");
});

test("a refusal that arrives on the sessions list is said back at its session", async () => {
  const { menuOf, end, Layout } = await loaded();
  Layout.arrangement.value = "phone";
  const answer = end("a");
  menuOf(null);
  await answer(500, { error: "no session host" });
  menuOf(null);
  assert.strictEqual(
    menuOf("a")?.end?.reason,
    "Could not end this session: no session host",
  );
});

test("a request that does not reach the board after its session was left says so at that session alone", async () => {
  const { menuOf, endUnsent } = await loaded();
  const failToSend = endUnsent("a");
  menuOf("b");
  await failToSend();
  assert.strictEqual(menuOf("b")?.end?.reason, "");
  assert.strictEqual(menuOf("a")?.end?.stage, "idle");
  assert.strictEqual(
    menuOf("a")?.end?.reason,
    "Could not reach the board. Try again.",
  );
});

test("each session keeps the reason of its own end until its next try", async () => {
  const { menuOf, end } = await loaded();
  await end("a")(500, { error: "no session host" });
  assert.strictEqual(menuOf("b")?.end?.reason, "");
  await end("b")(500, { error: "it did not stop" });
  assert.strictEqual(
    menuOf("a")?.end?.reason,
    "Could not end this session: no session host",
  );
  assert.strictEqual(
    menuOf("b")?.end?.reason,
    "Could not end this session: it did not stop",
  );
  end("a");
  assert.strictEqual(menuOf("a")?.end?.reason, "");
  assert.strictEqual(
    menuOf("b")?.end?.reason,
    "Could not end this session: it did not stop",
  );
});

test("the failure that the board reports is said for its session", async () => {
  const { menuOf, Board } = await loaded();
  Board.sessions.value = [
    session("a", { ending: { state: "failed", reason: "it did not stop" } }),
    session("b"),
  ];
  assert.strictEqual(
    menuOf("a")?.end?.reason,
    "Could not end this session: it did not stop",
  );
  assert.strictEqual(menuOf("b")?.end?.reason, "");
});

test("a starting session that is still listed long after its end was accepted could not be ended", async () => {
  const { menuOf, end } = await loaded();
  menuOf("starting:new");
  await end("starting:new")(202);
  assert.strictEqual(menuOf("starting:new")?.end?.stage, "ending");
  await vi.advanceTimersByTimeAsync(20000);
  assert.strictEqual(menuOf("starting:new")?.end?.stage, "idle");
  assert.strictEqual(
    menuOf("starting:new")?.end?.reason,
    "Could not end this session: it is still running",
  );
});

test("a starting session left before its end timed out says so when it is back on screen", async () => {
  const { menuOf, end, Layout } = await loaded();
  Layout.arrangement.value = "phone";
  menuOf("starting:new");
  await end("starting:new")(202);
  menuOf(null);
  await vi.advanceTimersByTimeAsync(20000);
  menuOf(null);
  assert.strictEqual(
    menuOf("starting:new")?.end?.reason,
    "Could not end this session: it is still running",
  );
});
