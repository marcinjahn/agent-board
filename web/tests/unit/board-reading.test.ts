import type { Signal } from "@preact/signals";
import assert from "node:assert";
import { afterEach, beforeEach, test, vi } from "vitest";

import type { TappedNotice } from "../../src/rules/tapped-notice.ts";

beforeEach(() => vi.resetModules());
afterEach(() => {
  vi.unstubAllGlobals();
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
    (path: string) =>
      new Promise((resolve, reject) => {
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
  const location = { hash };
  const pushState = vi.fn();
  const history = {
    state: null as unknown,
    pushState,
    replaceState: (state: unknown, _title: string, address?: string) => {
      history.state = state;
      if (address === undefined) return;
      location.hash = address;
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
  vi.stubGlobal("document", { visibilityState: "visible" });
  vi.stubGlobal("history", history);
  const tap = await import("../../src/stores/tap.ts");
  vi.doMock("../../src/page.tsx", () => ({
    setNote: (text: string) => void log.push("note " + text.slice(0, 35)),
    closeSheets: () => void log.push("sheets closed"),
    closeOverlays: () => {},
    hideStartForm: () => {},
  }));
  vi.doMock("../../src/open-session.ts", () => ({
    leaveSession: () => void log.push("session left"),
  }));
  vi.doMock("../../src/needs-you.ts", () => ({
    showNeedsYouCount: (count: number) => void log.push("count " + count),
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
    redraw: () => {},
    requestRedraw: doing("redraw"),
  }));
  vi.doMock("../../src/terminal.ts", () => ({
    handOverTerminal: doing("terminal handed over"),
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
    "count 0",
    "note The board server is not running. St",
  ]);
  assert.notStrictEqual(page.notifications.switchFacts.value, null);

  page.log.length = 0;
  page.reading.poll();
  await page.requests[2]?.answer({}, 500);
  assert.deepStrictEqual(page.log, ["count 0"]);

  page.log.length = 0;
  page.reading.poll();
  await page.requests[3]?.answer({ sessions: [] });
  assert.deepStrictEqual(page.log, [
    "place {",
    "note ",
    "}",
    "count 0",
    "notices",
    "details asked for",
    "controls read",
  ]);
});

test("a tapped notification opens its session once the board is read, and without a server too", async () => {
  const page = await loaded();

  page.reading.openTappedNotice({ sid: "a", view: "control", item: null });
  assert.ok(!page.log.includes("opened a control null"));
  await page.requests[0]?.answer({ sessions: [session("a")] });
  assert.strictEqual(page.log.at(-1), "opened a control null");

  page.reading.openTappedNotice({ sid: "b", view: null, item: "one" });
  await page.requests[1]?.fail();
  assert.strictEqual(page.log.at(-1), "opened b null one");
});

const openings = (log: string[]) =>
  log.filter((entry) => entry.startsWith("opened"));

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
