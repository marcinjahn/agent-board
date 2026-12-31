import type { Signal } from "@preact/signals";
import assert from "node:assert";
import { afterEach, beforeEach, test, vi } from "vitest";

import type { TappedNotice } from "../../src/rules/tapped-notice.ts";

beforeEach(() => vi.resetModules());
afterEach(() => {
  vi.unstubAllGlobals();
  vi.doUnmock("../../src/control-view.ts");
  vi.doUnmock("../../src/page.tsx");
  vi.doUnmock("../../src/needs-you.ts");
  vi.doUnmock("../../src/notices.ts");
  vi.doUnmock("../../src/open-session.ts");
  vi.doUnmock("../../src/place.ts");
  vi.doUnmock("../../src/redraw.ts");
  vi.doUnmock("../../src/session-controls.ts");
  vi.doUnmock("../../src/terminal.ts");
  vi.doUnmock("../../src/view-details.ts");
});

const settled = () => new Promise((resolve) => setTimeout(resolve));

type Answer = (body: unknown, status?: number) => Promise<void>;

/* The module in a page at `hash` with the list beside the session, with a server that answers a request when the test says so. `log`
   holds what the page did and which of the watched values changed, in that order. */
async function loaded(hash = "") {
  const log: string[] = [];
  const requests: {
    path: string;
    answer: Answer;
    fail: () => Promise<void>;
  }[] = [];
  vi.stubGlobal(
    "fetch",
    (path: string, options?: RequestInit) =>
      new Promise((resolve, reject) => {
        options?.signal?.addEventListener("abort", () =>
          reject(new DOMException("took too long", "AbortError")),
        );
        requests.push({
          path,
          answer: async (body, status = 200) => {
            resolve(new Response(JSON.stringify(body), { status }));
            await settled();
          },
          fail: async () => {
            reject(new TypeError("no server"));
            await settled();
          },
        });
      }),
  );
  const stored = new Map<string, string>();
  const localStorage = {
    getItem: (key: string) => stored.get(key) ?? null,
    setItem: (key: string, value: string) => void stored.set(key, value),
    removeItem: (key: string) => void stored.delete(key),
  };
  const location = { hash, pathname: "/", search: "" };
  const pushState = vi.fn();
  const history = {
    state: null as unknown,
    pushState,
    replaceState: (state: unknown, _title: string, address?: string) => {
      history.state = state;
      if (address === undefined) return;
      location.hash = address.startsWith("#") ? address : "";
      log.push("address " + address);
    },
    go: () => {},
  };
  const arrivals: (() => void)[] = [];
  const addEventListener = (type: string, listener: () => void) => {
    if (type === "popstate" || type === "hashchange") arrivals.push(listener);
  };
  /* The user or the system gives the open page another address. */
  function goTo(fragment: string) {
    location.hash = fragment;
    history.state = null;
    arrivals.forEach((listener) => listener());
  }
  vi.stubGlobal("window", { localStorage, addEventListener });
  vi.stubGlobal("location", location);
  const hidings: (() => void)[] = [];
  const document = {
    visibilityState: "visible",
    addEventListener: (type: string, listener: () => void) => {
      if (type === "visibilitychange") hidings.push(listener);
    },
  };
  function hide() {
    document.visibilityState = "hidden";
    hidings.forEach((listener) => listener());
  }
  vi.stubGlobal("document", document);
  vi.stubGlobal("history", history);
  vi.stubGlobal("setInterval", () => 0);
  const tap = await import("../../src/stores/tap.ts");
  vi.doMock("../../src/page.tsx", () => ({
    setNote: (text: string) => void log.push("note " + text.slice(0, 35)),
    closeSheets: () => void log.push("sheets closed"),
    closeOverlays: () => {},
    makeRoomForSheet: () => void log.push("room for a sheet"),
    drawControl: () => {},
    hideStartForm: () => {},
    drawTimeLabels: () => void log.push("times drawn"),
  }));
  vi.doMock("../../src/open-session.ts", () => ({
    leaveSession: () => void log.push("session left"),
  }));
  vi.doMock("../../src/needs-you.ts", () => ({
    showNeedsYouCount: (count: number) => void log.push("count " + count),
    hideNeedsYouCount: () => void log.push("count hidden"),
  }));
  vi.doMock("../../src/notices.ts", () => ({
    notifyOfBoard: () => void log.push("notices"),
    expectTap: (notice: TappedNotice, byAddress = false) => {
      tap.awaited.value = { notice, byAddress, readerMoved: false };
    },
    landTap: (notice: TappedNotice) => {
      if (tap.awaited.value?.notice !== notice) return;
      tap.awaited.value = null;
      log.push(`opened ${notice.sid} ${notice.view} ${notice.item}`);
    },
  }));

  const doing =
    (what: string) =>
    (...given: unknown[]) =>
      void log.push([what, ...given].join(" "));
  vi.doMock("../../src/place.ts", () => ({
    keepPlace: (change: () => void) => {
      log.push("place {");
      change();
      log.push("}");
    },
  }));
  vi.doMock("../../src/redraw.ts", () => ({
    redraw: doing("drawn"),
    requestRedraw: doing("redraw"),
  }));
  vi.doMock("../../src/terminal.ts", () => ({
    handOverTerminal: doing("terminal handed over"),
    resumeTerminal: () => {},
    showTerminalState: () => {},
    terminalConnection: () => null,
  }));
  vi.doMock("../../src/control-view.ts", () => ({
    inputsNow: () => ({}),
    drawHostAway: doing("host drawn as away"),
  }));
  vi.doMock("../../src/view-details.ts", () => ({
    reviewDetails: doing("details reviewed"),
    askForDetails: doing("details asked for"),
  }));
  vi.doMock("../../src/session-controls.ts", () => ({
    readSessionControls: doing("controls read"),
  }));

  const reading = await import("../../src/board-reading.ts");
  const layout = await import("../../src/stores/layout.ts");
  layout.arrangement.value = "desk";
  const board = await import("../../src/stores/board.ts");
  const selection = await import("../../src/stores/selection.ts");
  const terminal = await import("../../src/stores/terminal.ts");
  const ending = await import("../../src/stores/ending.ts");
  const starts = await import("../../src/stores/start-form.ts");
  const notifications = await import("../../src/stores/notifications.ts");

  function watch(values: Record<string, Signal<unknown>>) {
    for (const [name, value] of Object.entries(values)) {
      let first = true;
      value.subscribe(() => {
        if (!first) log.push(name);
        first = false;
      });
    }
  }
  return {
    reading,
    board,
    layout,
    selection,
    terminal,
    ending,
    starts,
    notifications,
    requests,
    log,
    stored,
    location,
    goTo,
    hide,
    pushState,
    watch,
  };
}

function session(id: string, more: object = {}) {
  return {
    id,
    live: true,
    updatedAt: "2026-01-01T00:00:00Z",
    items: [],
    ...more,
  };
}

test("a board is taken in: sessions, the move, what is forgotten, the choice, its items and details", async () => {
  const page = await loaded("#old/control");
  page.stored.set(
    "agent-board.views",
    JSON.stringify({ old: "control", gone: "control" }),
  );
  page.selection.sid.value = "old";
  page.selection.place.value = "control";
  page.terminal.terminalEnded.value = "old";
  page.ending.endRequests.value = {
    "starting:gone": { stage: "asking" },
  } as never;
  page.ending.endErrors.value = {
    gone: { reason: "Could not end this session", live: true },
  };
  page.starts.startsMade.value = {
    "starting:gone": { asked: "/work" },
  } as never;
  page.watch({
    sessions: page.board.sessions,
    starting: page.board.starting,
    phase: page.board.phase,
    images: page.board.images,
    command: page.board.command,
    moved: page.board.moved,
    sid: page.selection.sid,
    items: page.selection.items,
    "terminal end": page.terminal.terminalEnded,
    "starting ends": page.ending.endRequests,
    "end errors": page.ending.endErrors,
    "starts made": page.starts.startsMade,
  });

  const read = page.reading.refresh();
  await page.requests[0]?.answer({
    sessions: [session("new", { items: [{ id: "item" }] })],
    moved: { old: "new" },
    command: "agent-board",
    images: { max: 1 },
  });
  await read;

  assert.deepStrictEqual(page.log, [
    "place {",
    "sessions",
    "starting",
    "phase",
    "images",
    "command",
    "moved",
    "address #new/control",
    "terminal handed over old new",
    "sid",
    "items",
    "terminal end",
    "starting ends",
    "end errors",
    "starts made",
    "details reviewed",
    "redraw",
    "}",
    "count 0",
    "notices",
  ]);
  assert.strictEqual(page.selection.place.value, "control");
  assert.deepStrictEqual(
    JSON.parse(page.stored.get("agent-board.views") ?? ""),
    {
      new: "control",
    },
  );
  assert.strictEqual(page.pushState.mock.calls.length, 0);
});

test("why an end failed is kept only while the board lists its session as live", async () => {
  const page = await loaded();
  page.ending.endErrors.value = {
    gone: { reason: "it left the board", live: true },
    over: { reason: "it ended", live: true },
    on: { reason: "it runs", live: true },
    "starting:new": { reason: "it starts", live: true },
  };
  const board = {
    sessions: [session("on"), session("over", { live: false })],
    starting: [{ name: "new" }],
  };

  const first = page.reading.refresh();
  await page.requests[0]?.answer(board);
  await first;
  const kept = page.ending.endErrors.value;
  assert.deepStrictEqual(kept, {
    on: { reason: "it runs", live: true },
    "starting:new": { reason: "it starts", live: true },
  });

  const next = page.reading.refresh();
  await page.requests[1]?.answer({ ...board, command: "agent-board" });
  await next;
  assert.strictEqual(page.ending.endErrors.value, kept);
});

test("why an end failed is forgotten once the session is live again or no longer live", async () => {
  const page = await loaded();
  const pause = {
    state: "paused",
    forced: false,
    words: "Paused",
    askedAt: "2026-01-01T00:00:00Z",
  };
  const errors = {
    resumed: { reason: "its pause was not given up", live: false },
    over: { reason: "it did not end", live: true },
    on: { reason: "it did not end", live: true },
    paused: { reason: "its pause was not given up", live: false },
  };
  page.ending.endErrors.value = errors;
  async function read(...sessions: object[]) {
    const reads = page.reading.refresh();
    await page.requests.at(-1)?.answer({ sessions });
    await reads;
  }
  const paused = session("paused", { live: false, pause });

  await read(
    session("resumed", { live: false, pause }),
    session("over", { pause }),
    session("on"),
    paused,
  );
  assert.deepStrictEqual(page.ending.endErrors.value, errors);

  await read(
    session("resumed"),
    session("over", { live: false, pause }),
    session("on"),
    paused,
  );
  assert.deepStrictEqual(page.ending.endErrors.value, {
    on: errors.on,
    paused: errors.paused,
  });
});

test("sessions come newest first, and boards that could not be read after them", async () => {
  const page = await loaded();
  const read = page.reading.refresh();
  await page.requests[0]?.answer({
    sessions: [
      session("a"),
      session("b", { updatedAt: "2026-01-02T00:00:00Z" }),
    ],
    unreadable: [{ id: "c", live: true, error: "" }],
  });
  await read;
  assert.deepStrictEqual(
    page.board.sessions.value.map((s) => s.id),
    ["b", "a", "c"],
  );
  assert.strictEqual(page.selection.sid.value, "b");
  assert.strictEqual(page.location.hash, "#b");
});

test("the session on screen stays and gets the items of the new board", async () => {
  const page = await loaded("#a");
  for (const items of [[{ id: "first" }], [{ id: "second" }]]) {
    const read = page.reading.refresh();
    await page.requests.at(-1)?.answer({ sessions: [session("a", { items })] });
    await read;
    assert.strictEqual(page.selection.sid.value, "a");
    assert.deepStrictEqual(page.selection.items.value, items);
  }
});

test("an answer overtaken by that of a later read is not used", async () => {
  const page = await loaded();
  const first = page.reading.refresh();
  const second = page.reading.refresh();
  await page.requests[1]?.answer({ sessions: [session("later")] });
  await second;
  const settle = vi.fn();
  const third = page.reading.refresh(settle);
  await page.requests[0]?.answer({ sessions: [session("earlier")] });
  await first;
  assert.deepStrictEqual(
    page.board.sessions.value.map((s) => s.id),
    ["later"],
  );
  assert.strictEqual(page.board.shownRead.value, 2);
  assert.strictEqual(settle.mock.calls.length, 0);
  await page.requests[2]?.answer({ sessions: [session("later")] });
  await third;
  assert.strictEqual(settle.mock.calls.length, 1);
});

test("a change that waits for a board is made even when its answer was overtaken", async () => {
  const page = await loaded();
  const first = page.reading.refresh(() => void page.log.push("settled"));
  const second = page.reading.refresh();
  await page.requests[1]?.answer({ sessions: [] });
  await second;
  page.log.length = 0;
  await page.requests[0]?.answer({ sessions: [session("earlier")] });
  await first;
  assert.deepStrictEqual(page.board.sessions.value, []);
  assert.deepStrictEqual(page.log, [
    "place {",
    "settled",
    "redraw",
    "}",
    "count 0",
    "notices",
  ]);
});

test("a poll waits for the one before it", async () => {
  const page = await loaded();
  page.reading.poll();
  page.reading.poll();
  assert.strictEqual(page.requests.length, 1);
  await page.requests[0]?.answer({ sessions: [] });
  page.reading.poll();
  assert.strictEqual(page.requests.length, 2);
});

test("a lost server is said once and asked again, until it answers", async () => {
  const page = await loaded();
  page.reading.poll();
  await page.requests[0]?.answer({ sessions: [] });
  assert.deepStrictEqual(page.log.slice(-2), [
    "details asked for",
    "controls read",
  ]);
  assert.notStrictEqual(page.notifications.switchFacts.value, null);

  page.log.length = 0;
  page.notifications.switchFacts.value = null;
  page.reading.poll();
  await page.requests[1]?.fail();
  assert.deepStrictEqual(page.log, [
    "count hidden",
    "note The board server is not running. St",
    "host drawn as away",
    "place {",
    "times drawn",
    "}",
  ]);
  assert.notStrictEqual(page.notifications.switchFacts.value, null);

  page.log.length = 0;
  page.reading.poll();
  await page.requests[2]?.answer({}, 500);
  assert.deepStrictEqual(page.log, ["count hidden"]);

  page.log.length = 0;
  page.reading.poll();
  await page.requests[3]?.answer({ sessions: [] });
  assert.deepStrictEqual(page.log, [
    "place {",
    "note ",
    "times drawn",
    "}",
    "count 0",
    "notices",
    "details asked for",
    "controls read",
  ]);
});

const openings = (log: string[]) =>
  log.filter((entry) => entry.startsWith("opened"));

test("a tapped notification opens its session once the board is read", async () => {
  const page = await loaded();
  page.reading.openTappedNotice({ sid: "a", view: "control", item: null });
  assert.deepStrictEqual(openings(page.log), []);
  await page.requests[0]?.answer({ sessions: [session("a")] });
  assert.strictEqual(page.log.at(-1), "opened a control null");
});

test("a tapped notification waits for the next board where its own read fails", async () => {
  const page = await loaded();
  page.reading.poll();
  await page.requests[0]?.answer({ sessions: [session("b")] });

  page.reading.openTappedNotice({ sid: "b", view: null, item: "one" });
  await page.requests[1]?.fail();
  assert.deepStrictEqual(openings(page.log), []);

  page.reading.poll();
  await page.requests[2]?.answer({ sessions: [session("b")] });
  assert.deepStrictEqual(openings(page.log), ["opened b null one"]);

  page.reading.poll();
  await page.requests[3]?.answer({ sessions: [session("b")] });
  assert.strictEqual(openings(page.log).length, 1);
});

test("a first read that fails leaves the tapped notification for the first that succeeds", async () => {
  const page = await loaded("#a/item/one");
  page.reading.followAddress();
  page.reading.poll();
  await page.requests[0]?.fail();
  assert.deepStrictEqual(openings(page.log), []);
  assert.strictEqual(page.location.hash, "#a/item/one");

  page.reading.poll();
  await page.requests[1]?.answer({ sessions: [session("a")] });
  assert.deepStrictEqual(openings(page.log), ["opened a overview one"]);
});

test("each read of the board notes its time, also of a board that did not change", async () => {
  const page = await loaded();
  assert.strictEqual(page.board.lastRead.value, null);
  const before = Date.now();
  page.reading.poll();
  await page.requests[0]?.answer({ sessions: [] });
  assert.ok((page.board.lastRead.value ?? 0) >= before);

  page.board.lastRead.value = 1;
  page.reading.poll();
  await page.requests[1]?.fail();
  assert.strictEqual(page.board.lastRead.value, 1);

  page.reading.poll();
  await page.requests[2]?.answer({ sessions: [] });
  assert.ok((page.board.lastRead.value ?? 0) >= before);
});

test("a read without an answer in 10 seconds has failed, and the next one is asked", async () => {
  const page = await loaded();
  const limits: (() => void)[] = [];
  const realTimeout = setTimeout;
  vi.stubGlobal("setTimeout", (act: () => void, ms?: number) => {
    if (ms !== 10000) return realTimeout(act, ms);
    limits.push(act);
    return 0;
  });

  page.reading.poll();
  await settled();
  assert.strictEqual(page.board.offline.value, false);
  assert.strictEqual(limits.length, 1);
  limits[0]?.();
  await settled();
  assert.strictEqual(page.board.offline.value, true);

  page.reading.poll();
  assert.strictEqual(page.requests.length, 2);
  await page.requests[1]?.answer({ sessions: [] });
  assert.strictEqual(page.board.offline.value, false);
});

test("the last board read is kept: the first at once, the newest when the page is hidden", async () => {
  const page = await loaded();
  page.reading.startPolling();
  const first = { sessions: [session("first")] };
  await page.requests[0]?.answer(first);
  assert.deepStrictEqual(keptText(page.stored), first);

  const earlier = page.reading.refresh();
  const later = page.reading.refresh();
  const newest = { sessions: [session("later")] };
  await page.requests[2]?.answer(newest);
  await page.requests[1]?.answer({ sessions: [session("overtaken")] });
  await Promise.all([earlier, later]);
  assert.deepStrictEqual(keptText(page.stored), first);
  page.hide();
  assert.deepStrictEqual(keptText(page.stored), newest);
});

/* ---------- on the kept board ---------- */

const KEPT_BOARD = "agent-board.kept-board./";

const keptText = (stored: Map<string, string>) =>
  JSON.parse(JSON.parse(stored.get(KEPT_BOARD) ?? "").text);

/* A page that starts at `hash` with `board` kept on the device. */
async function onKeptBoard(
  board: object,
  hash = "",
  arrangement: "desk" | "phone" = "desk",
) {
  const page = await loaded(hash);
  page.layout.arrangement.value = arrangement;
  const readAt = Date.now() - 300000;
  page.stored.set(
    KEPT_BOARD,
    JSON.stringify({ readAt, text: JSON.stringify(board) }),
  );
  page.reading.followAddress();
  return { ...page, readAt };
}

const decision = { id: "one", kind: "decision", status: "open", title: "One" };
const twoSessions = {
  sessions: [session("a"), session("b", { items: [decision], needsYou: 1 })],
};

test("the kept board is drawn before the host answers, as no read", async () => {
  const page = await onKeptBoard(twoSessions, "#b");
  page.reading.startPolling();
  const kept = await import("../../src/stores/kept-board.ts");
  assert.strictEqual(page.board.phase.value, "kept");
  assert.deepStrictEqual(
    page.board.sessions.value.map((s) => s.id),
    ["a", "b"],
  );
  assert.strictEqual(page.selection.sid.value, "b");
  assert.deepStrictEqual(page.selection.items.value, [decision]);
  assert.ok(page.log.includes("drawn"));
  assert.strictEqual(kept.drawnFrom.value, page.readAt);
  assert.strictEqual(page.board.lastRead.value, null);

  await page.requests[0]?.answer(twoSessions);
  assert.strictEqual(page.board.phase.value, "ready");
  assert.strictEqual(kept.drawnFrom.value, null);
});

test("the kept board stays while the first read fails", async () => {
  const page = await onKeptBoard(twoSessions);
  page.reading.startPolling();
  await page.requests[0]?.fail();
  assert.strictEqual(page.board.phase.value, "kept");
  assert.strictEqual(page.board.offline.value, true);
  assert.strictEqual(page.board.sessions.value.length, 2);
});

test("the kept board gives no notice, counts nothing and writes no notified record", async () => {
  const page = await onKeptBoard(twoSessions);
  page.reading.startPolling();
  await settled();
  assert.deepStrictEqual(page.log, ["drawn"]);
  await page.requests[0]?.answer(twoSessions);
  assert.ok(page.log.includes("count 1"));
  assert.ok(page.log.includes("notices"));
});

test("the kept board changes nothing that is remembered", async () => {
  const page = await onKeptBoard(twoSessions, "#b/control");
  page.stored.set("agent-board.views", JSON.stringify({ gone: "control" }));
  const before = new Map(page.stored);
  page.reading.startPolling();
  await page.requests[0]?.fail();
  assert.deepStrictEqual(page.stored, before);

  page.reading.poll();
  await page.requests[1]?.answer(twoSessions);
  assert.deepStrictEqual(
    JSON.parse(page.stored.get("agent-board.views") ?? ""),
    { b: "control" },
  );
});

test("the kept board changes neither the address nor the history, and the first read does", async () => {
  const page = await onKeptBoard(twoSessions);
  page.reading.startPolling();
  assert.strictEqual(page.selection.sid.value, "a");
  assert.strictEqual(page.location.hash, "");
  assert.strictEqual(page.pushState.mock.calls.length, 0);

  await page.requests[0]?.answer(twoSessions);
  assert.strictEqual(page.selection.sid.value, "a");
  assert.strictEqual(page.location.hash, "#a");
  assert.strictEqual(page.pushState.mock.calls.length, 0);
});

test("on a phone the kept board leaves an address it does not know", async () => {
  const page = await onKeptBoard(twoSessions, "#new", "phone");
  page.reading.startPolling();
  assert.strictEqual(page.selection.sid.value, null);
  assert.strictEqual(page.location.hash, "#new");

  await page.requests[0]?.answer({ sessions: [session("new")] });
  assert.strictEqual(page.selection.sid.value, "new");
});

test("the kept board uses up no tapped notification, and the first read lands it", async () => {
  const page = await onKeptBoard(twoSessions, "#b/item/one");
  page.reading.startPolling();
  await settled();
  assert.strictEqual(page.selection.sid.value, "b");
  assert.deepStrictEqual(openings(page.log), []);
  assert.strictEqual(page.location.hash, "#b/item/one");

  await page.requests[0]?.answer(twoSessions);
  assert.deepStrictEqual(openings(page.log), ["opened b overview one"]);
  assert.strictEqual(page.location.hash, "#b");
});

test("the kept board hands no terminal over to the id that a session went on under", async () => {
  const moved = { sessions: [session("new")], moved: { old: "new" } };
  const page = await onKeptBoard(moved, "#old/control");
  page.reading.startPolling();
  assert.ok(!page.log.includes("terminal handed over old new"));
  assert.strictEqual(page.location.hash, "#old/control");

  await page.requests[0]?.answer(moved);
  assert.ok(page.log.includes("terminal handed over old new"));
  assert.strictEqual(page.location.hash, "#new/control");
});

test("the kept board has nothing asked of the host but the board", async () => {
  const page = await onKeptBoard(twoSessions, "#b");
  page.reading.startPolling();
  await page.requests[0]?.fail();
  assert.strictEqual(page.requests.length, 1);
  assert.ok(page.requests[0]?.path.includes("api/board"));
  for (const asked of ["details asked for", "controls read"])
    assert.ok(!page.log.includes(asked), asked);
});

const SUMMARY = { stamp: "1", waiting: 1, underWay: 0, offered: 0, calls: [] };
const withDeploys = { ...twoSessions, deploys: SUMMARY };
const QUEUE = {
  stamp: "1",
  hub: { state: "none", needing: 0, canStart: false },
  entries: [],
  offers: [],
};

const queueReads = (requests: { path: string }[]) =>
  requests.filter(({ path }) => path.endsWith("api/deploys")).length;

for (const [hash, entry] of [
  ["#deploys", null],
  ["#deploys/ferry-41", "ferry-41"],
] as const)
  for (const [name, board] of [
    ["with a summary", withDeploys],
    ["without one", twoSessions],
  ] as const)
    test(`a kept board ${name} stays at ${hash}, and the first read brings the queue once`, async () => {
      const page = await onKeptBoard(board, hash);
      const deploys = await import("../../src/stores/deploys.ts");
      page.reading.startPolling();
      assert.strictEqual(page.board.phase.value, "kept");
      assert.ok(page.stored.has(KEPT_BOARD));
      assert.strictEqual(deploys.chosen.value, true);

      await page.requests[0]?.fail();
      assert.strictEqual(queueReads(page.requests), 0);
      assert.strictEqual(deploys.opened.value, entry);
      assert.strictEqual(page.location.hash, hash);

      page.reading.poll();
      await page.requests[1]?.answer(board);
      await settled();
      assert.strictEqual(queueReads(page.requests), 1);
      assert.strictEqual(page.location.hash, hash);
      assert.strictEqual(page.pushState.mock.calls.length, 0);
    });

test("a queue stays while the host is away, and is read once with the first board after", async () => {
  const page = await loaded("#deploys");
  const deploys = await import("../../src/stores/deploys.ts");
  page.reading.poll();
  await page.requests[0]?.answer(withDeploys);
  assert.strictEqual(queueReads(page.requests), 1);
  await page.requests[1]?.answer(QUEUE);

  page.reading.poll();
  await page.requests[2]?.fail();
  page.reading.poll();
  await page.requests[3]?.fail();
  assert.strictEqual(queueReads(page.requests), 1);
  assert.deepStrictEqual(deploys.answer.value, QUEUE);

  page.reading.poll();
  await page.requests[4]?.answer({
    ...withDeploys,
    deploys: { ...SUMMARY, stamp: "2" },
  });
  assert.strictEqual(queueReads(page.requests), 2);
});

test("the kept board has no starting session looked up", async () => {
  const page = await onKeptBoard(twoSessions, "#starting:new");
  const { followStarting } = await import("../../src/selected-session.ts");
  page.reading.startPolling();
  assert.strictEqual(page.selection.sid.value, "starting:new");
  followStarting(null);
  assert.strictEqual(page.requests.length, 1);

  await page.requests[0]?.answer(twoSessions);
  assert.ok(page.requests[1]?.path.includes("start/new"));
});

test("a new address on the kept board shows its session and is left as it is", async () => {
  const page = await onKeptBoard(twoSessions, "#a");
  page.reading.startPolling();
  page.goTo("#b/item/one");
  assert.strictEqual(page.selection.sid.value, "b");
  assert.strictEqual(page.location.hash, "#b/item/one");
  assert.strictEqual(page.requests.length, 1);

  await page.requests[0]?.answer(twoSessions);
  assert.deepStrictEqual(openings(page.log), ["opened b overview one"]);
});

test("a kept board that is none is deleted, and the page loads as without one", async () => {
  const page = await loaded();
  page.stored.set(KEPT_BOARD, JSON.stringify({ readAt: 1, text: "{}" }));
  page.reading.startPolling();
  assert.strictEqual(page.board.phase.value, "loading");
  assert.ok(!page.stored.has(KEPT_BOARD));
  assert.strictEqual(page.requests.length, 1);
});

test("the item in the address is opened with the first board, and no later one opens it again", async () => {
  const page = await loaded("#a/item/one");
  page.reading.followAddress();
  const read = page.reading.refresh();
  await page.requests[0]?.answer({ sessions: [session("a")] });
  await read;
  assert.deepStrictEqual(openings(page.log), ["opened a overview one"]);
  assert.strictEqual(page.location.hash, "#a");

  const next = page.reading.refresh();
  await page.requests[1]?.answer({ sessions: [session("a", { needsYou: 1 })] });
  await next;
  assert.strictEqual(openings(page.log).length, 1);
});

test("a pairing link given to the open page opens the pairing screen and leaves no code in the address", async () => {
  const page = await loaded("#a");
  vi.stubGlobal("navigator", { userAgent: "", maxTouchPoints: 0 });
  vi.stubGlobal("matchMedia", () => ({ matches: false }));
  const pairing = await import("../../src/stores/pairing.ts");
  page.reading.followAddress();
  const read = page.reading.refresh();
  await page.requests[0]?.answer({ sessions: [session("a")] });
  await read;

  page.goTo("#pair=MADE-UP1");
  assert.strictEqual(pairing.pairingScreen.value?.code, "MADE-UP1");
  assert.strictEqual(page.location.hash, "#a");
  assert.strictEqual(page.selection.sid.value, "a");
});

test("a new address of an open page closes the settings before its session shows", async () => {
  const page = await loaded("#a");
  page.reading.followAddress();
  const read = page.reading.refresh();
  await page.requests[0]?.answer({ sessions: [session("a"), session("b")] });
  await read;
  assert.ok(!page.log.includes("sheets closed"));

  page.log.length = 0;
  page.watch({ sid: page.selection.sid });
  page.goTo("#b");
  assert.deepStrictEqual(
    page.log.filter((entry) => entry === "sheets closed" || entry === "sid"),
    ["sheets closed", "sid"],
  );
});

test("an item in the address of an open page is opened once the board is read", async () => {
  const page = await loaded("#a");
  page.reading.followAddress();
  const read = page.reading.refresh();
  await page.requests[0]?.answer({ sessions: [session("a"), session("b")] });
  await read;

  page.goTo("#b/item/one%2Ftwo");
  assert.strictEqual(page.selection.sid.value, "b");
  assert.deepStrictEqual(openings(page.log), []);
  await page.requests[1]?.answer({ sessions: [session("a"), session("b")] });
  assert.deepStrictEqual(openings(page.log), ["opened b overview one/two"]);
  assert.strictEqual(page.location.hash, "#b");
});

test("an address that names another session ends the wait for an item", async () => {
  const page = await loaded("#a");
  page.reading.followAddress();
  const read = page.reading.refresh();
  const sessions = [session("a"), session("b")];
  await page.requests[0]?.answer({ sessions });
  await read;

  page.goTo("#b/item/one");
  page.goTo("#a");
  await page.requests[1]?.answer({ sessions });
  assert.deepStrictEqual(openings(page.log), []);
  assert.strictEqual(page.selection.sid.value, "a");
});
