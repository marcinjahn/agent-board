import assert from "node:assert";
import { beforeEach, test } from "vitest";

import type { BoardReply, Item, Session } from "../../src/payloads.ts";
import { input, notices } from "../../src/rules/notification-rules.ts";
import { placesOnScreen } from "../../src/session-places.ts";
import * as Sessions from "../../src/sessions.ts";
import * as BoardStore from "../../src/stores/board.ts";
import * as DeploysStore from "../../src/stores/deploys.ts";
import * as RowStore from "../../src/stores/rows.ts";
import * as SelectionStore from "../../src/stores/selection.ts";
import * as ControlsStore from "../../src/stores/session-controls.ts";
import boardOfBefore from "../fixtures/payloads/board.ts";

function session(id: string, fields: Partial<Session> = {}): Session {
  return {
    id,
    needsYou: 0,
    live: true,
    controllable: false,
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

const ids = (sessions: Sessions.ListedSession[]) => sessions.map((s) => s.id);

beforeEach(() => {
  BoardStore.sessions.value = [
    session("running"),
    session("ended", { live: false }),
    session("archived", { live: false, archived: true }),
  ];
  BoardStore.starting.value = [starting];
  BoardStore.itemsBy.value = {};
  DeploysStore.summary.value = null;
  RowStore.pendingTags.value = {};
  RowStore.pendingSilences.value = {};
  SelectionStore.sid.value = null;
  SelectionStore.showEnded.value = false;
  SelectionStore.startingShown.value = null;
});

test("a row is for each running and starting session, and an ended one only on request", () => {
  assert.deepStrictEqual(ids(Sessions.tabbedSessions()), [
    "running",
    "starting:new",
  ]);
  SelectionStore.showEnded.value = true;
  assert.deepStrictEqual(ids(Sessions.tabbedSessions()), [
    "running",
    "ended",
    "starting:new",
  ]);
});

test("the rows stand by group, each group in the order of its sessions", () => {
  BoardStore.sessions.value = [
    session("ended", { live: false }),
    session("idle"),
    session("deciding"),
    session("reading"),
  ];
  BoardStore.itemsBy.value = { deciding: [DECISION], reading: [REPORT] };
  SelectionStore.showEnded.value = true;
  assert.deepStrictEqual(
    Sessions.sessionRows().map((row) => [row.group, row.session.id]),
    [
      ["waiting", "deciding"],
      ["running", "idle"],
      ["running", "reading"],
      ["running", "starting:new"],
      ["ended", "ended"],
    ],
  );
});

test("a row has the tag of the board, or the one the user just chose, and none for an unknown word", () => {
  BoardStore.starting.value = [];
  BoardStore.sessions.value = [
    session("tagged", { tag: "teal" }),
    session("plain"),
    session("unknown", { tag: "ochre" }),
    session("chosen", { tag: "teal" }),
    session("removed", { tag: "teal" }),
  ];
  RowStore.pendingTags.value = {
    chosen: { tag: "pink", answeredAt: null },
    removed: { tag: null, answeredAt: null },
  };
  assert.deepStrictEqual(
    Sessions.sessionRows().map((row) => [row.session.id, row.tag]),
    [
      ["tagged", "teal"],
      ["plain", null],
      ["unknown", null],
      ["chosen", "pink"],
      ["removed", null],
    ],
  );
});

test("the selected session keeps its row after it ended and is not counted as hidden", () => {
  SelectionStore.sid.value = "ended";
  assert.deepStrictEqual(ids(Sessions.visibleSessions()), ["running", "ended"]);
  assert.deepStrictEqual(ids(Sessions.endedSessions()), []);
  SelectionStore.sid.value = null;
  assert.deepStrictEqual(ids(Sessions.endedSessions()), ["ended"]);
});

test("the starting session on screen stays listed after it left the board", () => {
  BoardStore.starting.value = [];
  SelectionStore.startingShown.value = {
    session: starting,
    ended: null,
    over: null,
    asking: null,
  };
  assert.deepStrictEqual(ids(Sessions.startingSessions()), ["starting:new"]);
  assert.strictEqual(Sessions.sessionOf("starting:new"), starting);
});

const DECISION: Item = { id: "choice", kind: "decision", status: "open" };
const REPORT: Item = { id: "news", kind: "report", status: "open" };
const DIALOG = {
  id: "question",
  kind: "question",
  openedAt: "2026-01-01T00:00:00Z",
} as const;

test("decisions, open dialogs and reports to read count together, and only decisions are handed back", () => {
  BoardStore.itemsBy.value = {
    running: [
      DECISION,
      REPORT,
      {
        ...REPORT,
        id: "replied",
        pending: true,
        user: { answer: "Thanks" },
        typed: "sending",
      },
      { ...REPORT, id: "read", status: "done" },
    ],
  };
  const running = session("running", { mirroredItems: [DIALOG] });
  assert.deepStrictEqual(Sessions.waitingCount(running), {
    count: 3,
    toRead: 1,
  });
  assert.deepStrictEqual(Sessions.needsYou(running), [DECISION]);
});

test("the number of the browser tab is the sum over the sessions on the board", () => {
  BoardStore.sessions.value = [
    session("deciding", { mirroredItems: [DIALOG] }),
    session("reading"),
    session("ended", { live: false }),
  ];
  BoardStore.itemsBy.value = {
    deciding: [DECISION],
    reading: [REPORT],
    ended: [DECISION, REPORT],
  };
  assert.strictEqual(Sessions.needsYouCount(), 3);
});

const STOPPED = {
  state: "your_turn",
  since: "2026-01-01T00:00:00Z",
  reason: "error",
};

test("a stop on an error counts as one thing more that needs the user", () => {
  BoardStore.sessions.value = [
    session("stopped", { derivedState: STOPPED }),
    session("ended", { live: false, derivedState: STOPPED }),
  ];
  BoardStore.itemsBy.value = { stopped: [DECISION, REPORT] };
  const [stopped, ended] = BoardStore.sessions.value;
  assert.deepStrictEqual(Sessions.waitingCount(stopped), {
    count: 3,
    toRead: 1,
  });
  assert.deepStrictEqual(Sessions.waitingCount(ended), {
    count: 0,
    toRead: 0,
  });
  assert.strictEqual(Sessions.needsYouCount(), 3);
});

test("the number on Overview leaves out the stop, which the row keeps", () => {
  const stopped = session("stopped", { derivedState: STOPPED });
  BoardStore.sessions.value = [stopped];
  const counts = () => ({
    items: placesOnScreen(stopped).waiting.count,
    row: Sessions.sessionRows().find((r) => r.session.id === "stopped")?.count,
  });
  assert.deepStrictEqual(counts(), { items: 0, row: 1 });
  BoardStore.itemsBy.value = {
    stopped: [DECISION, { ...DECISION, id: "another" }],
  };
  assert.deepStrictEqual(counts(), { items: 2, row: 3 });
});

test("a session with only reports to read shows their number and does not wait for the user", () => {
  const stopped = session("reading", {
    derivedState: {
      state: "your_turn",
      since: "2026-01-01T00:00:00Z",
      reason: "finished",
    },
  });
  BoardStore.sessions.value = [stopped];
  BoardStore.itemsBy.value = { reading: [REPORT] };
  const { state, count, toRead } = Sessions.sessionShown(stopped);
  assert.deepStrictEqual(
    { state, count, toRead },
    { state: "your_turn", count: 1, toRead: 1 },
  );
  const row = Sessions.sessionRows().find((r) => r.session.id === "reading");
  assert.strictEqual(row?.group, "running");
  assert.strictEqual(Sessions.otherSessionsWaiting(), 0);
});

test("read reports never wait: no count, no mark, no number in the title and no notice", () => {
  const read: Item[] = [
    { ...REPORT, id: "closed", status: "done" },
    { ...REPORT, id: "dropped", status: "dropped" },
    {
      ...REPORT,
      id: "replied",
      pending: true,
      user: { answer: "Thanks" },
      typed: "sending",
    },
  ];
  const reading = session("reading", { items: read });
  BoardStore.starting.value = [];
  BoardStore.sessions.value = [reading];
  BoardStore.itemsBy.value = { reading: read };

  assert.deepStrictEqual(Sessions.reportsToRead(reading), []);
  assert.deepStrictEqual(Sessions.waitingCount(reading), {
    count: 0,
    toRead: 0,
  });
  assert.strictEqual(Sessions.needsYouCount(), 0);
  assert.strictEqual(Sessions.otherSessionsWaiting(), 0);
  assert.deepStrictEqual(
    Sessions.sessionRows().map((row) => [row.group, row.count]),
    [["running", 0]],
  );
  assert.deepStrictEqual(notices([input(reading, read)]), []);
});

test("the back arrow counts the sessions that wait for the user in the list, without the selected one", () => {
  const doing = (state: string, reason = "") => ({
    derivedState: { state, since: "2026-01-01T00:00:00Z", reason },
  });
  BoardStore.sessions.value = [
    session("blocked", doing("blocked")),
    session("failed", doing("your_turn", "error")),
    session("working", doing("working")),
    session("reading and deciding"),
    session("reading"),
    session("idle"),
    session("selected"),
  ];
  BoardStore.itemsBy.value = {
    working: [DECISION],
    "reading and deciding": [REPORT, DECISION],
    reading: [REPORT],
    selected: [DECISION],
  };
  SelectionStore.sid.value = "selected";
  const waiting = Sessions.sessionRows().filter((r) => r.group === "waiting");
  assert.deepStrictEqual(ids(waiting.map((row) => row.session)), [
    "blocked",
    "failed",
    "working",
    "reading and deciding",
    "selected",
  ]);
  assert.strictEqual(Sessions.otherSessionsWaiting(), 4);
  SelectionStore.sid.value = null;
  assert.strictEqual(Sessions.otherSessionsWaiting(), 5);
});

const SINCE = "2026-01-01T00:00:00Z";
const PAUSE = {
  state: "paused",
  forced: false,
  words: "Paused",
  askedAt: SINCE,
  pausedAt: SINCE,
} as const;

test("a paused session that is not live has a row without unfolding the ended ones", () => {
  BoardStore.starting.value = [];
  BoardStore.sessions.value = [
    session("paused", { live: false, pause: PAUSE }),
    session("ended", { live: false }),
    session("archived", { live: false, archived: true, pause: PAUSE }),
  ];
  assert.deepStrictEqual(ids(Sessions.tabbedSessions()), ["paused"]);
  assert.deepStrictEqual(ids(Sessions.endedSessions()), ["ended"]);
  assert.deepStrictEqual(
    Sessions.sessionRows().map((row) => row.group),
    ["paused"],
  );
});

test("a session that is being resumed has the only row of its start", () => {
  const resuming = (name: string | null) => [
    session("a", {
      live: false,
      pause: PAUSE,
      resuming: { name, words: "Resuming…" },
    }),
  ];
  BoardStore.sessions.value = resuming("new");
  assert.deepStrictEqual(ids(Sessions.tabbedSessions()), ["a"]);
  assert.ok(Sessions.sessionOf("starting:new"));
  for (const name of ["another", null]) {
    BoardStore.sessions.value = resuming(name);
    assert.deepStrictEqual(ids(Sessions.tabbedSessions()), [
      "a",
      "starting:new",
    ]);
  }
});

test("a silenced session keeps its count and calls for the user in no total", () => {
  BoardStore.starting.value = [];
  BoardStore.sessions.value = [
    session("silenced", { silenced: { since: SINCE } }),
    session("deciding"),
    session("chosen"),
    session("unsilenced", { silenced: { since: SINCE } }),
  ];
  BoardStore.itemsBy.value = {
    silenced: [DECISION, REPORT],
    deciding: [DECISION],
    chosen: [DECISION],
    unsilenced: [DECISION],
  };
  RowStore.pendingSilences.value = {
    chosen: { silenced: true, at: SINCE, answeredAt: null },
    unsilenced: { silenced: false, at: SINCE, answeredAt: null },
  };
  assert.deepStrictEqual(
    Sessions.sessionRows().map(({ session: { id }, count, calls }) => [
      id,
      count,
      calls,
    ]),
    [
      ["silenced", 2, false],
      ["deciding", 1, true],
      ["chosen", 1, false],
      ["unsilenced", 1, true],
    ],
  );
  assert.strictEqual(Sessions.needsYouCount(), 2);
  assert.strictEqual(Sessions.otherSessionsWaiting(), 2);
});

test("the deploys that wait are in the one total, also while the hub is silenced, and in no count of a session", () => {
  BoardStore.starting.value = [];
  BoardStore.sessions.value = [
    session("hub", { silenced: { since: SINCE } }),
    session("deciding"),
  ];
  BoardStore.itemsBy.value = { hub: [DECISION], deciding: [DECISION] };
  DeploysStore.summary.value = {
    stamp: "1",
    waiting: 2,
    underWay: 5,
    offered: 7,
    calls: [
      { key: "accept:other", kind: "accept" },
      { key: "held:a:1", kind: "held", id: "a", repo: "shop", number: 42 },
    ],
  };
  assert.strictEqual(Sessions.needsYouCount(), 3);
  assert.deepStrictEqual(
    Sessions.sessionRows().map(({ count }) => count),
    [1, 1],
  );
  assert.strictEqual(Sessions.otherSessionsWaiting(), 1);
});

test("what calls for the user is live, on the board and not silenced", () => {
  const calls = (fields: Partial<Session>) =>
    Sessions.callsForUser(session("a", fields));
  assert.strictEqual(calls({}), true);
  assert.strictEqual(calls({ pause: PAUSE }), true);
  assert.strictEqual(calls({ live: false }), false);
  assert.strictEqual(calls({ archived: true }), false);
  assert.strictEqual(calls({ silenced: { since: SINCE } }), false);
});

test("nothing waits in a paused session that is not running", () => {
  BoardStore.itemsBy.value = { a: [DECISION, REPORT] };
  const count = (fields: Partial<Session>) =>
    Sessions.waitingCount(session("a", fields)).count;
  assert.strictEqual(count({ pause: PAUSE }), 2);
  assert.strictEqual(count({ pause: { ...PAUSE, notRunning: true } }), 0);
  assert.strictEqual(count({ live: false, pause: PAUSE }), 0);
});

/* What the page made of this sample while it knew of no pause and no silence. */
test("a board of a server without pauses is listed, counted and told of as before", () => {
  const { sessions, unreadable } = boardOfBefore as BoardReply;
  BoardStore.sessions.value = [
    ...sessions,
    ...unreadable.map(({ id, live, error }) => ({
      id,
      live,
      displayedTitle: "Unreadable board",
      unreadable: error,
      items: [] as [],
    })),
  ];
  BoardStore.starting.value = [];
  BoardStore.itemsBy.value = Object.fromEntries(
    sessions.map((one): [string, Item[]] => [one.id, one.items]),
  );
  SelectionStore.showEnded.value = true;
  assert.strictEqual(ControlsStore.controls.value, null);
  assert.deepStrictEqual(
    Sessions.sessionRows().map((row) => [
      row.group,
      row.session.id,
      row.count,
      row.mark.tone,
      row.words.join(" · "),
    ]),
    [
      ["waiting", "checkout", 4, "accent", "Could not deliver."],
      ["waiting", "search", 0, "needs", "Could not be ended"],
      ["running", "audit", 0, "accent", "Ending…"],
      ["running", "login", 0, "idle", "Your turn"],
      ["running", "payments", 0, "idle", "Idle"],
      ["running", "reports", 0, "accent", "Ending…"],
      ["ended", "unreadable", 0, "faint", "This board could not be read"],
    ],
  );
  assert.strictEqual(Sessions.needsYouCount(), 4);
  assert.strictEqual(Sessions.otherSessionsWaiting(), 2);
  assert.deepStrictEqual(
    notices(sessions.map((one) => input(one, one.items))).map(
      ({ sid, kind, entries }) => [sid, kind, entries.map(({ id }) => id)],
    ),
    [
      ["checkout", "items", ["colour"]],
      ["checkout", "reports", ["slow-tests"]],
      ["login", "turn", ["2026-03-02T10:00:00.000Z"]],
      ["search", "blocked", ["2026-03-02T10:00:00.000Z"]],
    ],
  );
});
