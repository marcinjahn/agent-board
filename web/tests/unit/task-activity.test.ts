import assert from "node:assert";
import { test } from "vitest";

import type { TaskTimeline, WaitsOn } from "../../src/payloads.ts";
import { activityOf, isTimeline } from "../../src/rules/task-activity.ts";
import { withEarlier } from "../../src/rules/task-timeline.ts";
import finished from "../fixtures/payloads/task-timeline-finished.ts";
import off from "../fixtures/payloads/task-timeline-off.ts";
import untied from "../fixtures/payloads/task-timeline-untied.ts";
import waiting from "../fixtures/payloads/task-timeline-waiting.ts";
import inWork from "../fixtures/payloads/task-timeline.ts";

/* The block's lines as name and words, or its sentence. */
function said(timeline: TaskTimeline, inProgress = true) {
  const activity = activityOf(timeline, inProgress);
  if (!activity) return null;
  if ("sentence" in activity) return activity.sentence;
  return activity.facts.map((fact) => {
    if (fact.kind === "says") return [fact.name, fact.says.text];
    return [fact.name, fact.kind === "time" ? fact.at : fact.text];
  });
}

const line = (name: string, more: Partial<TaskTimeline>, inProgress = true) => {
  const lines = said({ ...inWork, ...more }, inProgress);
  assert.ok(Array.isArray(lines));
  return lines.find(([its]) => its === name)?.[1];
};

const forUser = (timeline: TaskTimeline) => {
  const activity = activityOf(timeline, true);
  assert.ok(activity && "facts" in activity);
  return activity.facts.flatMap((fact) =>
    fact.kind === "text" && fact.forUser ? [fact.name] : [],
  );
};

const NO_CALLS = {
  edits: 0,
  commands: 0,
  failedCommands: 0,
  readsAndSearches: 0,
  others: 0,
};

test("a task in progress says all there is, in one order", () => {
  assert.deepStrictEqual(said(inWork), [
    ["Now", "Run the unit tests · 6\u00a0min"],
    ["Last heard", inWork.lastEventAt],
    ["So far", "3 edits, 5 commands, 1 failed, 2 reads, 1 other call"],
    ["Files", "edited 2 files so far"],
    ["Agents", "2: 1 task agent, 1 helper"],
  ]);
});

test("a task not in progress says only what was done", () => {
  assert.deepStrictEqual(said({ ...waiting, launches: 2 }, false)?.slice(-1), [
    ["Launches", "2"],
  ]);
  for (const name of ["Now", "Last heard", "Waits on"])
    assert.strictEqual(line(name, waiting, false), undefined);
  assert.strictEqual(line("So far", {}, false), undefined);
  assert.strictEqual(line("Calls", {}, false), line("So far", {}));
  assert.strictEqual(line("Calls", {}), undefined);
  assert.strictEqual(line("Files", finished, false), "edited 1 file");
  assert.strictEqual(line("Files", {}, false), "edited 2 files");
});

test("what is not there has no line", () => {
  const nothing: TaskTimeline = {
    ...inWork,
    now: null,
    lastEventAt: undefined,
    waitsOn: null,
    calls: NO_CALLS,
    launches: 1,
    lines: [],
    agents: { ...inWork.agents, taskAgents: 0, helpers: 0, sum: 0 },
  };
  assert.strictEqual(said(nothing), null);
});

test("only a wait on the user is marked as one", () => {
  assert.strictEqual(
    line("Waits on", waiting),
    "a permission in the terminal: Install the packages",
  );
  assert.deepStrictEqual(forUser(waiting), ["Waits on"]);

  const waitsOn = (wait: Omit<WaitsOn, "since">): WaitsOn => ({
    since: "2026-03-02T09:30:00.000Z",
    ...wait,
  });
  assert.strictEqual(
    line("Waits on", {
      waitsOn: waitsOn({ kind: "permission", tool: "Bash" }),
    }),
    "a permission in the terminal: Bash",
  );
  assert.strictEqual(
    line("Waits on", { waitsOn: waitsOn({ kind: "permission" }) }),
    "a permission in the terminal",
  );
  const record = { ...inWork, waitsOn: waitsOn({ kind: "record" }) };
  assert.strictEqual(
    line("Waits on", record),
    "its session, to record the result",
  );
  assert.deepStrictEqual(forUser(record), []);
  assert.strictEqual(
    line("Waits on", { waitsOn: waitsOn({ kind: "newer" }) }),
    undefined,
  );
});

test("the calls leave out a zero and know one from many", () => {
  const calls = (more: Partial<TaskTimeline["calls"]>) =>
    line("So far", { calls: { ...NO_CALLS, ...more } });
  assert.strictEqual(
    calls({
      edits: 14,
      commands: 9,
      failedCommands: 2,
      readsAndSearches: 31,
      others: 3,
    }),
    "14 edits, 9 commands, 2 failed, 31 reads, 3 other calls",
  );
  assert.strictEqual(
    calls({ edits: 1, commands: 1, readsAndSearches: 1, others: 1 }),
    "1 edit, 1 command, 1 read, 1 other call",
  );
  assert.strictEqual(calls({ readsAndSearches: 2 }), "2 reads");
  assert.strictEqual(calls({}), undefined);
});

test("the agents are summed where there are both kinds, and at least that many where some may lack", () => {
  const agents = (more: Partial<TaskTimeline["agents"]>) =>
    line("Agents", { agents: { ...inWork.agents, helpers: 0, ...more } });
  assert.strictEqual(agents({ sum: 1 }), "1 task agent");
  assert.strictEqual(
    agents({ helpers: 2, sum: 3 }),
    "3: 1 task agent, 2 helpers",
  );
  assert.strictEqual(
    agents({ helpers: 2, sum: 3, atLeast: ["begunAnew"] }),
    "at least 3: 1 task agent, 2 helpers",
  );
  assert.strictEqual(agents({ taskAgents: 0, helpers: 1, sum: 1 }), "1 helper");
});

test("launches are said from the second on", () => {
  assert.strictEqual(line("Launches", { launches: 1 }), undefined);
  assert.strictEqual(line("Launches", { launches: 3 }), "3");
});

test("no number of files is said where it is not known", () => {
  assert.strictEqual(line("Files", { callsNotKept: 1 }), undefined);
});

test("the files are counted over all pages once these reach the first line", () => {
  const newest = {
    ...inWork,
    lines: inWork.lines.slice(5),
    earlier: "c1",
  };
  const before = inWork.lines.slice(0, 5);
  assert.strictEqual(line("Files", newest), undefined);
  assert.strictEqual(
    line("Files", withEarlier(newest, [{ lines: before, earlier: "c0" }])),
    undefined,
  );
  assert.strictEqual(
    line("Files", withEarlier(newest, [{ lines: before, earlier: null }])),
    "edited 2 files so far",
  );
});

test("a task without a known agent says why there is nothing, while it is in progress", () => {
  assert.strictEqual(
    said({ ...untied, reports: true }),
    "No activity is known for this task yet.",
  );
  assert.strictEqual(
    said({ ...untied, reports: false }),
    "This session reports no activity: it was not started with agent-board launch.",
  );
  assert.strictEqual(said({ ...untied, reports: true }, false), null);
  assert.strictEqual(said({ ...untied, reports: false }, false), null);
});

test("with the setting off, what the answer still gives is said and nothing else", () => {
  const lines = said(off);
  assert.ok(Array.isArray(lines));
  const names = lines.map(([name]) => name);
  assert.ok(names.includes("So far"));
  assert.ok(!names.includes("Files"));
});

test("a reply without what is read here is no timeline", () => {
  for (const timeline of [inWork, finished, off, untied, waiting])
    assert.ok(isTimeline(timeline));
  const replies = [
    null,
    "text",
    {},
    { ...inWork, stamp: 1 },
    { ...inWork, calls: null },
    { ...inWork, agents: {} },
    { ...inWork, lines: [null] },
    { ...inWork, lines: [{ kind: "edit" }] },
    { ...inWork, lines: [{ ...inWork.lines[0], at: 1 }] },
    { ...inWork, lines: [{ ...inWork.lines[0], text: null }] },
    { ...inWork, earlier: 1 },
    { ...inWork, earlier: undefined },
  ];
  for (const reply of replies)
    assert.ok(!isTimeline(reply), JSON.stringify(reply));
});
