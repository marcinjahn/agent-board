import assert from "node:assert";
import { afterEach, beforeEach, describe, test, vi } from "vitest";

import type { PageProps } from "../../src/components/page.tsx";
import type { MenuSnapshot } from "../../src/components/session-menu.tsx";
import type { Pause, Session, SessionControls } from "../../src/payloads.ts";
import { BrowserHistory } from "./browser-history.ts";

const MOCKED = [
  "../../src/page.tsx",
  "../../src/redraw.ts",
  "../../src/place.ts",
  "../../src/control-view.ts",
  "../../src/board-reading.ts",
  "../../src/components/end-control.tsx",
  "../../src/components/archive-control.tsx",
  "../../src/components/pause-control.tsx",
  "../../src/components/tag-control.tsx",
  "../../src/components/session-id-control.tsx",
  "../../src/sheet-place.ts",
  "../../src/terminal.ts",
  "../../src/view-details.ts",
  "../../src/needs-you.ts",
  "preact",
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
  vi.doMock("../../src/components/archive-control.tsx", () => ({
    archiveControlHasFocus: () => false,
    focusArchiveControl: () => false,
  }));
  vi.doMock("../../src/components/pause-control.tsx", () => ({
    pauseControlHasFocus: () => false,
    focusPauseControl: () => false,
  }));
  vi.doMock("../../src/components/tag-control.tsx", () => ({
    tagControlHasFocus: () => false,
    focusTagControl: () => false,
  }));
  vi.doMock("../../src/components/session-id-control.tsx", () => ({
    sessionIdControlHasFocus: () => false,
    focusSessionIdControl: () => false,
  }));
  const End = await import("../../src/end-session.ts");
  const Board = await import("../../src/stores/board.ts");
  const Layout = await import("../../src/stores/layout.ts");
  const Rows = await import("../../src/stores/rows.ts");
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
  const Controls = await import("../../src/stores/session-controls.ts");
  return {
    ...End,
    menuOf,
    end,
    endUnsent,
    Board,
    Controls,
    Layout,
    Rows,
    Selection,
  };
}

test("the end is offered for the live session on screen in every arrangement", async () => {
  const { menuOf, Layout } = await loaded();
  for (const arrangement of ["phone", "desk"] as const) {
    Layout.arrangement.value = arrangement;
    for (const sid of ["a", "starting:new"]) {
      const menu = menuOf(sid);
      assert.strictEqual(menu?.usable, true, `${sid} ${arrangement}`);
      assert.strictEqual(menu?.end?.sid, sid, `${sid} ${arrangement}`);
      assert.strictEqual(menu?.end?.stage, "idle", `${sid} ${arrangement}`);
    }
  }
});

const unasked = (sid: string) => ({ sid, confirming: false, failed: false });
const untagged = (sid: string) => ({ sid, chosen: null, failed: false });

test("the menu of a live session offers its end and its archiving", async () => {
  const { menuOf } = await loaded();
  const menu = menuOf("a");
  assert.strictEqual(menu?.usable, true);
  assert.strictEqual(menu?.live, true);
  assert.deepStrictEqual(menu?.archive, unasked("a"));
});

test("the menu of a session without a terminal holds its tag and its archiving, and without a session there is none", async () => {
  const { menuOf } = await loaded();
  for (const sid of ["over", "apart"])
    assert.deepStrictEqual(menuOf(sid), {
      sid,
      title: "Untitled session",
      usable: true,
      live: false,
      end: null,
      archive: unasked(sid),
      tag: untagged(sid),
      pause: null,
      attach: null,
      sessionId: sid,
    });
  assert.strictEqual(menuOf(null), null);
});

test("the menu has the id of a live and of an ended session, and none of a starting one", async () => {
  const { menuOf } = await loaded();
  for (const [sid, id] of [
    ["a", "a"],
    ["over", "over"],
    ["starting:new", null],
  ])
    assert.strictEqual(menuOf(sid)?.sessionId, id, `${sid}`);
});

test("the menu marks the tag of its session, or the one the user just chose, and none for an unknown word", async () => {
  const { menuOf, Board, Rows, Selection } = await loaded();
  Board.sessions.value = [
    session("a", { tag: "teal" }),
    session("over", { live: false, tag: "pink" }),
    session("unknown", { tag: "ochre" }),
  ];
  assert.strictEqual(menuOf("a")?.tag?.chosen, "teal");
  assert.strictEqual(menuOf("over")?.tag?.chosen, "pink");
  assert.strictEqual(menuOf("unknown")?.tag?.chosen, null);

  Rows.pendingTags.value = { a: { tag: "lime", answeredAt: null } };
  Selection.tagFailed.value = "over";
  assert.deepStrictEqual(menuOf("a")?.tag, {
    sid: "a",
    chosen: "lime",
    failed: false,
  });
  assert.strictEqual(menuOf("over")?.tag?.failed, true);
});

test("a starting session is neither tagged nor archived, and the menu of an unreadable one holds its id alone", async () => {
  const { menuOf, Board } = await loaded();
  assert.strictEqual(menuOf("starting:new")?.tag, null);
  assert.strictEqual(menuOf("starting:new")?.archive, null);
  assert.strictEqual(menuOf("starting:new")?.usable, true);
  Board.sessions.value = [
    { ...session("broken"), unreadable: "not JSON" } as Session,
  ];
  assert.deepStrictEqual(menuOf("broken"), {
    sid: "broken",
    title: "Untitled session",
    usable: true,
    live: false,
    end: null,
    archive: null,
    tag: null,
    pause: null,
    attach: null,
    sessionId: "broken",
  });
});

test("the menu has the whole title of its session, whatever state that is in", async () => {
  const { menuOf, Board } = await loaded();
  const longest = "Sort the atlases by region. ".repeat(8).slice(0, 200);
  const unreadable = {
    ...session("broken", { displayedTitle: "Unreadable board" }),
    unreadable: "not JSON",
  } as Session;
  Board.sessions.value = [
    session("a", { displayedTitle: "Count the chairs" }),
    session("over", { live: false, displayedTitle: "Fold the maps" }),
    session("long", { displayedTitle: longest }),
    unreadable,
  ];
  assert.strictEqual(longest.length, 200);
  for (const [sid, title] of [
    ["a", "Count the chairs"],
    ["over", "Fold the maps"],
    ["starting:new", "new"],
    ["broken", "Unreadable board"],
    ["long", longest],
  ])
    assert.strictEqual(menuOf(sid)?.title, title, sid);
});

test("the menu says the question of the archiving and its failure, and asking to end takes both back", async () => {
  const { menuOf, askToEnd, Selection } = await loaded();
  Selection.confirmArchive.value = "a";
  Selection.archiveFailed.value = "a";
  assert.deepStrictEqual(menuOf("a")?.archive, {
    sid: "a",
    confirming: true,
    failed: true,
  });
  assert.deepStrictEqual(menuOf("b")?.archive, unasked("b"));
  askToEnd("a");
  assert.deepStrictEqual(menuOf("a")?.archive, unasked("a"));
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

test("while the host is away no end is asked for or begun", async () => {
  const { menuOf, askToEnd, endSession, Board } = await loaded();
  Board.offline.value = true;
  askToEnd("a");
  assert.strictEqual(menuOf("a")?.end?.stage, "idle");
  /* A request would wait here for its answer. */
  await endSession("a");
  assert.strictEqual(menuOf("a")?.end?.stage, "idle");
  assert.strictEqual(menuOf("a")?.end?.reason, "");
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

function pauseIn(state: Pause["state"], fields: Partial<Pause> = {}): Pause {
  return {
    state,
    forced: false,
    words: "Paused",
    askedAt: "2026-01-01T10:00:00.000Z",
    ...fields,
  };
}

const PAUSABLE: SessionControls = { pausable: true };
const OVER: SessionControls = { pausable: false, why: "not_live" };

/* Each kind of session with the entries that its menu has, and the line in their place. */
const PAUSE_ENTRIES: {
  name: string;
  fields: Partial<Session>;
  can: SessionControls;
  entries: string[];
  why?: string;
}[] = [
  {
    name: "live and pausable",
    fields: {},
    can: PAUSABLE,
    entries: ["pause", "force"],
  },
  {
    name: "pausing",
    fields: { pause: pauseIn("pausing") },
    can: PAUSABLE,
    entries: ["force", "resume"],
  },
  {
    name: "pausing, forced",
    fields: { pause: pauseIn("pausing", { forced: true }) },
    can: PAUSABLE,
    entries: ["resume"],
  },
  {
    name: "paused",
    fields: { pause: pauseIn("paused") },
    can: PAUSABLE,
    entries: ["resume"],
  },
  {
    name: "resuming by a typed message",
    fields: { pause: pauseIn("resuming") },
    can: PAUSABLE,
    entries: [],
  },
  {
    name: "not started with the launcher",
    fields: {},
    can: { pausable: false, why: "not_launched" },
    entries: [],
    why: "Cannot be paused from the board: not started with the launcher",
  },
  {
    name: "a terminal that takes no messages",
    fields: {},
    can: { pausable: false, why: "takes_no_messages" },
    entries: [],
    why: "Cannot be paused from the board: its terminal takes no messages",
  },
  {
    name: "ended, one location",
    fields: { live: false },
    can: { ...OVER, resumable: true, locations: ["host"] },
    entries: ["resume"],
  },
  {
    name: "ended, two locations",
    fields: { live: false },
    can: { ...OVER, resumable: true, locations: ["host", "cage"] },
    entries: ["resume", "resume-in"],
  },
  {
    name: "ended, the cage alone",
    fields: { live: false },
    can: { ...OVER, resumable: true, locations: ["cage"] },
    entries: ["resume", "resume-in"],
  },
  {
    name: "ended while paused",
    fields: { live: false, pause: pauseIn("paused") },
    can: { ...OVER, resumable: true, locations: ["host"] },
    entries: ["resume"],
  },
  {
    name: "ended, not resumable",
    fields: { live: false },
    can: { ...OVER, resumable: false, whyNotResumable: "no_record" },
    entries: [],
  },
  {
    name: "a start under way",
    fields: { live: false, resuming: { name: null, words: "Resuming…" } },
    can: { ...OVER, resumable: true, locations: ["host"] },
    entries: [],
  },
];

for (const { name, fields, can, entries, why = "" } of PAUSE_ENTRIES)
  test(`the menu's entries to pause and resume: ${name}`, async () => {
    const { menuOf, Board, Controls } = await loaded();
    Board.sessions.value = [session("a", fields)];
    Controls.controls.value = { a: can };
    const pause = menuOf("a")?.pause;
    assert.deepStrictEqual(pause?.entries, entries);
    assert.strictEqual(pause?.why, why);
    assert.deepStrictEqual(pause?.silence, { silenced: false, failed: "" });
  });

test("the menu silences a session on the board, not an archived or a starting one, and nothing without session controls", async () => {
  const { menuOf, Board, Controls } = await loaded();
  Board.sessions.value = [
    session("a", { silenced: { since: "2026-01-01T10:00:00.000Z" } }),
    session("archived", { archived: true }),
  ];
  assert.strictEqual(menuOf("a")?.pause, null);
  Controls.controls.value = {};
  assert.strictEqual(menuOf("a")?.pause?.silence?.silenced, true);
  assert.strictEqual(menuOf("archived")?.pause, null);
  assert.strictEqual(menuOf("starting:new")?.pause, null);
});

test("the menu says why a press was refused, and nothing of one that was made", async () => {
  const { menuOf, Controls } = await loaded();
  Controls.controls.value = { a: PAUSABLE };
  const outcome = {
    press: "pause",
    words: "Try again.",
    standing: "",
  } as const;
  Controls.pressOutcomes.value = { a: { ...outcome, ok: false } };
  assert.strictEqual(menuOf("a")?.pause?.failed, "Try again.");
  Controls.pressOutcomes.value = { a: { ...outcome, ok: true } };
  assert.strictEqual(menuOf("a")?.pause?.failed, "");
});

test("the end of a paused session names its pause, also once nothing of it runs", async () => {
  const { menuOf, Board } = await loaded();
  assert.strictEqual(menuOf("a")?.end?.pause, "none");
  const pause = pauseIn("paused");
  Board.sessions.value = [
    session("a", { pause }),
    session("over", { live: false, pause }),
    session("back", {
      live: false,
      pause,
      resuming: { name: null, words: "Resuming…" },
    }),
  ];
  assert.strictEqual(menuOf("a")?.end?.pause, "with");
  assert.strictEqual(menuOf("over")?.end?.pause, "only");
  assert.strictEqual(menuOf("back")?.end, null);
});

test("a pause that is given up leaves nothing to end, and one that is not says why", async () => {
  const over = session("a", { live: false, pause: pauseIn("paused") });
  const { menuOf, end, Board } = await loaded(() => {
    if (accepted) Board.sessions.value = [session("a", { live: false })];
  });
  let accepted = false;
  Board.sessions.value = [over];
  menuOf("a");
  await end("a")(500, { error: "the disk is full" });
  assert.strictEqual(
    menuOf("a")?.end?.reason,
    "Could not give up the pause: the disk is full",
  );
  accepted = true;
  await end("a")(200, { pauseEnded: true });
  assert.strictEqual(menuOf("a")?.end, null);
});

test("the menu joins and opens a live session that has a name", async () => {
  const { menuOf, Board, Selection } = await loaded();
  Board.sessions.value = [
    session("a", { name: "made-up" }),
    session("b"),
    session("over", { live: false, name: "gone" }),
  ];
  assert.deepStrictEqual(menuOf("a")?.attach, {
    sid: "a",
    name: "made-up",
    underWay: false,
    said: null,
  });
  assert.strictEqual(menuOf("b")?.attach, null);
  assert.strictEqual(menuOf("over")?.attach, null);

  Selection.windowsOpening.value = { a: true };
  assert.strictEqual(menuOf("a")?.attach?.underWay, true);

  const ofA = {
    sid: "a",
    look: "failure" as const,
    words: "no desktop",
    names: [],
  };
  Selection.windowSaid.value = ofA;
  assert.deepStrictEqual(menuOf("a")?.attach?.said, ofA);
  Selection.windowSaid.value = { ...ofA, sid: "b" };
  assert.strictEqual(menuOf("a")?.attach?.said, null);
});

/* The page at the session a, drawn nowhere, with its menu open. */
async function menuOnThePage() {
  let ofA: Partial<Session> = {};
  let refused = false;
  let answer: object = {};
  const board = () => ({ sessions: [session("a", ofA), session("b")] });
  vi.stubGlobal("fetch", async (path: string) => {
    if (path.startsWith("api/board"))
      return new Response(JSON.stringify(board()));
    if (refused) return new Response("{}", { status: 500 });
    ofA = { archived: true };
    return new Response(JSON.stringify(answer));
  });
  const browser = new BrowserHistory("#a");
  let arrangement = "desk";
  const wrap = { getAttribute: () => arrangement };
  vi.stubGlobal("HTMLElement", class {});
  vi.stubGlobal("document", {
    visibilityState: "visible",
    activeElement: null,
    getElementById: () => null,
    querySelector: (selector: string) => (selector === ".wrap" ? wrap : null),
    querySelectorAll: () => [],
    addEventListener: () => {},
  });
  vi.stubGlobal("history", browser);
  vi.stubGlobal("location", browser.location);
  vi.stubGlobal("window", {
    localStorage: { getItem: () => null, setItem() {}, removeItem() {} },
    addEventListener: browser.addEventListener,
    setTimeout: (act: () => void, ms: number) => setTimeout(act, ms),
  });
  vi.stubGlobal("matchMedia", () => ({
    matches: false,
    addEventListener() {},
  }));
  let drawn: PageProps | undefined;
  vi.doMock("preact", async (original) => ({
    ...(await original<typeof import("preact")>()),
    render: (page: { props: PageProps }) => {
      drawn = page.props;
    },
  }));
  vi.doMock("../../src/needs-you.ts", () => ({
    showNeedsYouCount: () => {},
    hideNeedsYouCount: () => {},
  }));
  vi.doMock("../../src/place.ts", () => ({
    keepPlace: (change: () => void) => change(),
    openRows: () => [],
  }));
  /* Of a redraw, only what it does to the menu. */
  let redrawn = () => {};
  vi.doMock("../../src/redraw.ts", () => ({
    redraw: () => redrawn(),
    requestRedraw: () => redrawn(),
  }));
  vi.doMock("../../src/control-view.ts", async (original) => ({
    ...(await original<object>()),
    rescaleTerminalSoon: () => {},
  }));
  vi.doMock("../../src/sheet-place.ts", () => ({ placeSheet: () => {} }));
  vi.doMock("../../src/terminal.ts", () => ({
    handOverTerminal: () => {},
    resumeTerminal: () => {},
    showTerminalState: () => {},
    terminalConnection: () => null,
  }));
  vi.doMock("../../src/view-details.ts", () => ({
    reviewDetails: () => {},
    askForDetails: () => {},
  }));

  const Layout = await import("../../src/stores/layout.ts");
  Layout.arrangement.value = "desk";
  const Board = await import("../../src/stores/board.ts");
  const Selection = await import("../../src/stores/selection.ts");
  const Reading = await import("../../src/board-reading.ts");
  const Page = await import("../../src/page.tsx");
  const Changes = await import("../../src/board-changes.ts");
  const End = await import("../../src/end-session.ts");
  const { openHistory } = await import("../../src/page-history.ts");
  const draw = () => End.drawEndControl()();

  Reading.followAddress();
  openHistory();
  await Reading.refresh();
  redrawn = draw;
  draw();
  Layout.menuOpen.value = true;

  return {
    ...Changes,
    ...End,
    Page,
    Layout,
    Board,
    Selection,
    menu: () => drawn!.menu!,
    draw,
    refuse: () => {
      refused = true;
    },
    answerWith: (body: object) => {
      answer = body;
    },
    /* Reads a board that has the session a with these fields. */
    readWith: (fields: Partial<Session>) => {
      ofA = fields;
      return Reading.refresh();
    },
  };
}

type OnThePage = Awaited<ReturnType<typeof menuOnThePage>>;

const WAYS_TO_CLOSE: Record<string, (page: OnThePage) => unknown> = {
  "by itself": ({ Page }) => Page.closeSessionMenu(),
  "by going back": ({ Page }) => Page.closeOverlays(["sheet"]),
  "for the settings": ({ Page }) => Page.openSettings({} as HTMLElement),
  "for another session": ({ Page, menu }) =>
    Page.drawMenu({
      ...menu(),
      sid: "b",
      archive: unasked("b"),
      tag: untagged("b"),
    }),
  "when its session stops being live": ({ Page, menu }) =>
    Page.drawMenu({ ...menu(), live: false, end: null }),
};

describe("the menu on the page", { timeout: 30_000 }, () => {
  beforeEach(() => {
    vi.useRealTimers();
  });

  for (const [way, close] of Object.entries(WAYS_TO_CLOSE))
    test(`closed ${way}, it forgets the question and the failures`, async () => {
      const page = await menuOnThePage();
      page.askToArchive("a");
      page.Selection.archiveFailed.value = "a";
      page.Selection.tagFailed.value = "a";
      page.draw();
      assert.strictEqual(page.menu().tag?.failed, true);
      assert.deepStrictEqual(page.menu().archive, {
        sid: "a",
        confirming: true,
        failed: true,
      });

      close(page);
      assert.strictEqual(page.Layout.menuOpen.value, false);
      assert.strictEqual(page.Selection.confirmArchive.value, null);
      assert.strictEqual(page.Selection.archiveFailed.value, null);
      assert.strictEqual(page.Selection.tagFailed.value, null);
      const { sid, archive, tag } = page.menu();
      assert.deepStrictEqual(archive, unasked(sid));
      assert.deepStrictEqual(tag, untagged(sid));
    });

  test("it stays open and says that the window opened, which is asked for once", async () => {
    const page = await menuOnThePage();
    const { openSessionWindow } = await import("../../src/session-window.ts");
    await page.readWith({ name: "made-up" });
    page.draw();
    const opened = openSessionWindow("a");
    assert.strictEqual(page.menu().attach?.underWay, true);
    await openSessionWindow("a");
    assert.strictEqual(page.menu().attach?.said, null);
    await opened;
    assert.strictEqual(page.Layout.menuOpen.value, true);
    assert.strictEqual(page.menu().attach?.underWay, false);
    assert.deepStrictEqual(page.menu().attach?.said, {
      sid: "a",
      look: "plain",
      words: "A window opened on the desktop",
      names: [],
    });
  });

  test("it cuts a sentence at whole names, the longest first", async () => {
    /* The module needs the page that this sets up. */
    await menuOnThePage();
    const { splitAtNames } = await import("../../src/session-window.ts");
    assert.deepStrictEqual(
      splitAtNames("DP-3, not eDP-3 or DP-30: DP-3", ["DP-3"]),
      ["", "DP-3", ", not eDP-3 or DP-30: ", "DP-3", ""],
    );
    assert.deepStrictEqual(
      splitAtNames("on Maker Model and Maker", ["Maker", "Maker Model"]),
      ["on ", "Maker Model", " and ", "Maker", ""],
    );
    assert.deepStrictEqual(splitAtNames("on (1.0), not 110", ["(1.0)", "1."]), [
      "on ",
      "(1.0)",
      ", not 110",
    ]);
    assert.deepStrictEqual(splitAtNames("no names", []), ["no names"]);
    assert.deepStrictEqual(splitAtNames("no names", [""]), ["no names"]);
  });

  test("of the answer it keeps the sentence and the outputs that are named", async () => {
    const page = await menuOnThePage();
    const { openSessionWindow } = await import("../../src/session-window.ts");
    await page.readWith({ name: "made-up" });
    page.draw();
    const says = "A window opened on DP-3, because DP-9 is not connected";
    page.answerWith({
      window: {
        outcome: "opened",
        output: "DP-3",
        fallback: { configured: "DP-9", reason: "notConnected", used: "" },
        says,
      },
    });
    await openSessionWindow("a");
    assert.deepStrictEqual(page.menu().attach?.said, {
      sid: "a",
      look: "plain",
      words: says,
      names: ["DP-3", "DP-9"],
    });
  });

  test("closed while a window is being opened, it says nothing of it later", async () => {
    const page = await menuOnThePage();
    const { openSessionWindow } = await import("../../src/session-window.ts");
    await page.readWith({ name: "made-up" });
    page.draw();
    const opened = openSessionWindow("a");
    page.Page.closeSessionMenu();
    await opened;
    assert.strictEqual(page.Selection.windowSaid.value, null);
  });

  test("no window is asked for while the host is away", async () => {
    const page = await menuOnThePage();
    const { openSessionWindow } = await import("../../src/session-window.ts");
    await page.readWith({ name: "made-up" });
    page.Board.offline.value = true;
    const opened = openSessionWindow("a");
    assert.deepStrictEqual(page.Selection.windowsOpening.value, {});
    await opened;
    assert.strictEqual(page.Selection.windowSaid.value, null);
    assert.strictEqual(page.Layout.menuOpen.value, true);
  });

  test("it stays open and says why there is no window, until it is closed", async () => {
    const page = await menuOnThePage();
    const { openSessionWindow } = await import("../../src/session-window.ts");
    await page.readWith({ name: "made-up" });
    page.draw();
    page.refuse();
    await openSessionWindow("a");
    assert.strictEqual(page.Layout.menuOpen.value, true);
    assert.strictEqual(page.menu().attach?.underWay, false);
    assert.deepStrictEqual(page.menu().attach?.said, {
      sid: "a",
      look: "failure",
      words: "HTTP 500",
      names: [],
    });

    page.Page.closeSessionMenu();
    assert.strictEqual(page.Selection.windowSaid.value, null);
  });

  test("asking one of its two questions takes back the other", async () => {
    const page = await menuOnThePage();
    page.askToArchive("a");
    page.askToEnd("a");
    assert.strictEqual(page.menu().end?.stage, "confirming");
    assert.deepStrictEqual(page.menu().archive, unasked("a"));

    page.askToArchive("a");
    assert.strictEqual(page.menu().end?.stage, "idle");
    assert.strictEqual(page.menu().archive?.confirming, true);
  });

  test("it closes once the session is archived, which stays selected", async () => {
    const page = await menuOnThePage();
    page.askToArchive("a");
    await page.archive("a");
    assert.strictEqual(page.Layout.menuOpen.value, false);
    assert.strictEqual(page.Selection.sid.value, "a");
    assert.deepStrictEqual(page.menu().archive, unasked("a"));
  });

  test("it stays open and says that the session was not archived, and the page's note does not", async () => {
    const page = await menuOnThePage();
    page.askToArchive("a");
    page.refuse();
    await page.archive("a");
    assert.strictEqual(page.Layout.menuOpen.value, true);
    assert.deepStrictEqual(page.menu().archive, {
      sid: "a",
      confirming: true,
      failed: true,
    });
    assert.strictEqual(page.Board.note.value, "");
  });

  test("it says why a pause was not given up, and no longer once the session was resumed", async () => {
    const page = await menuOnThePage();
    const paused = { live: false, pause: pauseIn("paused") };
    await page.readWith(paused);
    page.askToEnd("a");
    page.refuse();
    await page.endSession("a");
    page.draw();
    assert.match(page.menu().end?.reason ?? "", /^Could not give up the pause/);

    await page.readWith({ ...paused, updatedAt: "2026-01-01T11:00:00.000Z" });
    page.draw();
    assert.match(page.menu().end?.reason ?? "", /^Could not give up the pause/);

    await page.readWith({});
    page.draw();
    assert.strictEqual(page.menu().end?.pause, "none");
    assert.strictEqual(page.menu().end?.reason, "");
  });
});
