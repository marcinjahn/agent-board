import assert from "node:assert";
import { beforeEach, test } from "vitest";

import type { Item, Session } from "../../src/payloads.ts";
import * as Sessions from "../../src/sessions.ts";
import * as BoardStore from "../../src/stores/board.ts";
import * as RowStore from "../../src/stores/rows.ts";
import * as SelectionStore from "../../src/stores/selection.ts";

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
  RowStore.pendingTags.value = {};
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
