import assert from "node:assert";
import { beforeEach, test } from "vitest";

import type { Item, Session } from "../../src/payloads.ts";
import * as Sessions from "../../src/sessions.ts";
import * as BoardStore from "../../src/stores/board.ts";
import * as SelectionStore from "../../src/stores/selection.ts";

function session(id: string, fields: Partial<Session> = {}): Session {
  return { id, needsYou: 0, live: true, controllable: false, items: [], ...fields };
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
  SelectionStore.sid.value = null;
  SelectionStore.showEnded.value = false;
  SelectionStore.startingShown.value = null;
});

test("a row is for each running and starting session, and an ended one only on request", () => {
  assert.deepStrictEqual(ids(Sessions.tabbedSessions()), ["running", "starting:new"]);
  SelectionStore.showEnded.value = true;
  assert.deepStrictEqual(ids(Sessions.tabbedSessions()), ["running", "ended", "starting:new"]);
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

test("open mirrored items count with what needs the user, but are not handed back", () => {
  const item: Item = { id: "a", kind: "action", status: "open" };
  BoardStore.itemsBy.value = { running: [item] };
  const running = session("running", {
    mirroredItems: [{ id: "question", kind: "question", openedAt: "2026-01-01T00:00:00Z" }],
  });
  BoardStore.sessions.value = [running];
  assert.deepStrictEqual(Sessions.needsYou(running), [item]);
  assert.strictEqual(Sessions.needsYouCount(), 2);
});
