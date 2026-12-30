import assert from "node:assert";
import { test } from "vitest";

import {
  openSessionsName,
  sessionsRail,
} from "../../src/rules/sessions-rail.ts";
import type { ListedRow } from "../../src/rules/sessions-rail.ts";

function row(id: string, group: ListedRow["group"]): ListedRow {
  return {
    id,
    group,
    title: "Session " + id,
    railMark: { drawing: "ring", tone: "idle" },
    words: ["State of " + id],
    current: false,
    tag: null,
    calls: group === "waiting",
  };
}

test("the rail lists the sessions that have not ended, in the list's order, and counts those that wait", () => {
  const rail = sessionsRail([
    row("a", "waiting"),
    row("b", "waiting"),
    row("c", "running"),
    row("d", "ended"),
  ]);
  assert.deepStrictEqual(
    rail.sessions.map((session) => session.id),
    ["a", "b", "c"],
  );
  assert.strictEqual(rail.waiting, 2);
});

test("a silenced session stands in the rail as one and is not counted", () => {
  const rail = sessionsRail([
    { ...row("a", "waiting"), calls: false, silenced: true },
    row("b", "waiting"),
    row("c", "paused"),
  ]);
  assert.deepStrictEqual(
    rail.sessions.map(({ id, silenced }) => [id, silenced]),
    [
      ["a", true],
      ["b", undefined],
      ["c", undefined],
    ],
  );
  assert.strictEqual(rail.waiting, 1);
});

test("a session of the rail has a pause of its own to show only where its mark shows none", () => {
  const rail = sessionsRail([
    { ...row("a", "waiting"), paused: true },
    { ...row("b", "paused"), paused: true },
    row("c", "waiting"),
  ]);
  assert.deepStrictEqual(
    rail.sessions.map(({ id, paused }) => [id, paused]),
    [
      ["a", true],
      ["b", undefined],
      ["c", undefined],
    ],
  );
});

test("a session of the rail says what waits and its state, as its row does", () => {
  const rail = sessionsRail([
    { ...row("a", "running"), words: ["2 to read", "Working"] },
    { ...row("b", "running"), words: ["Working"] },
  ]);
  assert.deepStrictEqual(
    rail.sessions.map((session) => session.state),
    ["2 to read · Working", "Working"],
  );
});

test("a session of the rail has the tag of its row", () => {
  const rail = sessionsRail([
    { ...row("a", "waiting"), tag: "teal" },
    row("b", "running"),
  ]);
  assert.deepStrictEqual(
    rail.sessions.map((session) => session.tag),
    ["teal", null],
  );
});

test("the button that opens the sessions says how many wait, if any do", () => {
  assert.strictEqual(openSessionsName(0), "Open the sessions");
  assert.strictEqual(openSessionsName(1), "Open the sessions, 1 waiting");
  assert.strictEqual(openSessionsName(3), "Open the sessions, 3 waiting");
});
