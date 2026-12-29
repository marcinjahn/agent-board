import assert from "node:assert";
import { test } from "vitest";

import type { TaskTimeline, TimelineLine } from "../../src/payloads.ts";
import {
  lacksEarlier,
  takeOverRows,
  timelineHead,
  timelineRows,
  withEarlier,
} from "../../src/rules/task-timeline.ts";
import sample from "../fixtures/payloads/task-timeline.ts";

/* In the zone the test runs in, which is the one the times are said in. */
const local = (day: number, hour: number, minute: number, second = 0) =>
  new Date(2026, 2, day, hour, minute, second).toISOString();

const NOW = Date.parse(local(2, 10, 30));

const lineOf = (more: Partial<TimelineLine> = {}): TimelineLine => ({
  kind: "command",
  at: local(2, 10, 12),
  text: "Check the types",
  marks: [],
  ...more,
});

const timelineOf = (
  lines: TimelineLine[],
  more: Partial<TaskTimeline> = {},
): TaskTimeline => ({ ...sample, lines, ...more });

const rowsOf = (
  lines: TimelineLine[],
  more: Partial<TaskTimeline> = {},
  now = NOW,
) => timelineRows(timelineOf(lines, more), now);

const rowOf = (more: Partial<TimelineLine>, now = NOW) =>
  rowsOf([lineOf(more)], {}, now)[0]!;

const wordsOf = (more: Partial<TimelineLine>, now = NOW) =>
  rowOf(more, now).marks.map(({ word }) => word);

test("each kind says its text, and has words of its own where the text is empty", () => {
  const withoutText: [kind: string, words: string][] = [
    ["edit", ""],
    ["command", ""],
    ["launch", ""],
    ["call", ""],
    ["reads", ""],
    ["launchedAgain", "launched again"],
    ["helper", "a helper began"],
    ["resumed", "resumed"],
    ["unreadable", "a batch could not be read"],
  ];
  for (const [kind, words] of withoutText) {
    assert.strictEqual(rowOf({ kind, text: "Its text" }).text, "Its text");
    assert.strictEqual(rowOf({ kind, text: "" }).text, words, kind);
  }
});

test("a line of an unknown kind is its text alone", () => {
  const { text, marks, took, count, agent, command } = rowOf({
    kind: "newer",
    text: "Something new",
    marks: ["failed"],
    durationMs: 5000,
    count: 3,
    command: { text: "npm test" },
  });
  assert.deepStrictEqual(
    { text, marks, took, count, agent, command },
    {
      text: "Something new",
      marks: [],
      took: "",
      count: "",
      agent: "",
      command: "",
    },
  );
});

test("each mark has a drawing and a word, and none is in the colour of what waits for the user", () => {
  const words: [mark: string, word: string][] = [
    ["running", "running"],
    ["failed", "failed"],
    ["interrupted", "interrupted"],
    ["denied", "not allowed"],
    ["refused", "refused"],
    ["outsideWorkspace", "outside its workspace"],
  ];
  for (const [mark, word] of words) {
    const { marks } = rowOf({ marks: [mark] }, Date.parse(local(2, 10, 12)));
    assert.deepStrictEqual(
      marks.map((its) => its.word),
      [word],
    );
    assert.ok(marks[0]!.mark.drawing);
    assert.notStrictEqual(marks[0]!.mark.tone, "needs");
  }
  assert.deepStrictEqual(wordsOf({ marks: ["failed", "outsideWorkspace"] }), [
    "failed",
    "outside its workspace",
  ]);
});

test("a call that is over says nothing of how it ended, also where nobody told that", () => {
  for (const kind of ["edit", "command", "launch", "call", "reads", "helper"])
    for (const marks of [[], ["unknown"]]) {
      const row = rowOf({ kind, marks, file: "src/numbat.ts" });
      assert.deepStrictEqual(row.marks, [], kind);
      assert.ok(!/known|done/.test(row.text + row.spoken), kind);
    }
  assert.deepStrictEqual(wordsOf({ marks: ["unknown", "outsideWorkspace"] }), [
    "outside its workspace",
  ]);
});

test("an edit says the name of its file, and the whole path where that is unfolded or heard", () => {
  const edit = { kind: "edit", text: "edited a file" };
  const { text, file, spoken } = rowOf({ ...edit, file: "web/src/numbat.ts" });
  assert.deepStrictEqual(
    { text, file, spoken },
    {
      text: "edited numbat.ts",
      file: "web/src/numbat.ts",
      spoken: "edited web/src/numbat.ts",
    },
  );
  for (const row of [
    rowOf(edit),
    rowsOf([lineOf({ ...edit, file: "numbat.ts" })], { setting: "off" })[0]!,
  ])
    assert.deepStrictEqual(
      [row.text, row.file, row.spoken],
      ["edited a file", "", ""],
    );
});

test("an unknown mark is left out", () => {
  const { text, marks } = rowOf({ marks: ["newer"] });
  assert.strictEqual(text, "Check the types");
  assert.deepStrictEqual(marks, []);
});

test("what runs says for how many minutes, where that is known", () => {
  const marks = ["running"];
  assert.deepStrictEqual(wordsOf({ marks }), ["running 18 min"]);
  assert.deepStrictEqual(wordsOf({ marks }, Date.parse(local(2, 10, 12, 59))), [
    "running",
  ]);
  assert.deepStrictEqual(wordsOf({ marks }, Date.parse(local(2, 10, 0))), [
    "running",
  ]);
  assert.deepStrictEqual(wordsOf({ marks, count: 2 }), ["running"]);
});

test("a duration is said from a second on, and a count from two on", () => {
  assert.strictEqual(rowOf({}).took, "");
  assert.strictEqual(rowOf({ durationMs: 999 }).took, "");
  assert.strictEqual(rowOf({ durationMs: 1000 }).took, "1 s");
  assert.strictEqual(rowOf({}).count, "");
  assert.strictEqual(rowOf({ count: 1 }).count, "");
  assert.strictEqual(rowOf({ kind: "edit", count: 3 }).count, "×3");
  assert.strictEqual(
    rowOf({ kind: "reads", text: "read 3 files", count: 3 }).count,
    "",
  );
});

test("a line says its day where that is not the day of the line before", () => {
  const rows = rowsOf([
    lineOf({ at: local(1, 23, 58) }),
    lineOf({ at: local(1, 23, 59) }),
    lineOf({ at: local(2, 0, 1) }),
    lineOf({ at: local(2, 9, 5) }),
  ]);
  assert.deepStrictEqual(
    rows.map(({ clock }) => clock),
    ["1 Mar 23:58", "23:59", "2 Mar 00:01", "09:05"],
  );
  assert.strictEqual(rowOf({}).clock, "10:12");
  assert.strictEqual(rowOf({ at: "soon" }).clock, "");
});

test("a helper's line names it by what it was begun for", () => {
  const rows = rowsOf([
    lineOf({ agent: "a" }),
    lineOf({ kind: "helper", agent: "b", text: "Find the texts" }),
    lineOf({ agent: "b" }),
    lineOf({ kind: "helper", agent: "c", text: "" }),
    lineOf({ agent: "c" }),
    lineOf({}),
  ]);
  assert.deepStrictEqual(
    rows.map(({ agent }) => agent),
    ["", "", "Find the texts", "", "a helper", ""],
  );
});

test("a helper's lines stand a step in, and all further ones two, with who launched them", () => {
  const helper = (agent: string, text: string, launchedBy?: string) =>
    lineOf({ kind: "helper", agent, text, ...(launchedBy && { launchedBy }) });
  const rows = rowsOf([
    lineOf({ agent: "a" }),
    helper("b", "Find the texts"),
    lineOf({ agent: "b" }),
    helper("c", "Read one", "b"),
    lineOf({ agent: "c" }),
    helper("d", "Read a part", "c"),
    lineOf({ agent: "d" }),
    helper("e", "Read more", "not held"),
  ]);
  assert.deepStrictEqual(
    rows.map(({ depth, launchedBy }) => [depth, launchedBy]),
    [
      [0, ""],
      [1, ""],
      [1, ""],
      [2, "launched by Find the texts"],
      [2, ""],
      [2, "launched by Read one"],
      [2, ""],
      [2, "launched by a helper"],
    ],
  );
});

test("only a command that was kept unfolds, and none with the setting off", () => {
  const command = { text: "npm test", cut: true };
  const row = rowOf({ command });
  assert.strictEqual(row.command, "npm test");
  assert.ok(row.isCut);
  assert.ok(!rowOf({ command: { text: "npm test" } }).isCut);
  assert.strictEqual(rowOf({}).command, "");
  assert.strictEqual(
    rowsOf([lineOf({ command })], { setting: "off" })[0]!.command,
    "",
  );
});

test("equal lines have keys of their own, which further lines after them leave as they are", () => {
  const equal = [lineOf(), lineOf(), lineOf()];
  const keys = rowsOf(equal).map(({ key }) => key);
  assert.strictEqual(new Set(keys).size, 3);
  assert.deepStrictEqual(
    rowsOf([...equal, lineOf({ at: local(2, 10, 13) }), lineOf()])
      .slice(0, 3)
      .map(({ key }) => key),
    keys,
  );
});

test("a row that says the same stays the same object", () => {
  const first = lineOf({ text: "First", marks: ["failed"] });
  const last = lineOf({ text: "Last", marks: ["running"] });
  const before = rowsOf([first, last]);
  assert.strictEqual(takeOverRows(before, rowsOf([first, last])), before);

  const ended = takeOverRows(
    before,
    rowsOf([first, { ...last, marks: [], durationMs: 2000 }]),
  );
  assert.strictEqual(ended[0], before[0]);
  assert.notStrictEqual(ended[1], before[1]);

  const later = takeOverRows(
    before,
    rowsOf([first, last], {}, NOW + 5 * 60000),
  );
  assert.strictEqual(later[0], before[0]);
  assert.deepStrictEqual(
    later[1]!.marks.map(({ word }) => word),
    ["running 23 min"],
  );
});

test("the head has the calls with their span, or with the first time where lines are missing", () => {
  const lines = [
    lineOf({ at: local(2, 10, 12) }),
    lineOf({ at: local(2, 10, 38) }),
  ];
  const calls = { edits: 14, commands: 9, readsAndSearches: 21, others: 3 };
  assert.strictEqual(
    timelineHead(timelineOf(lines, { calls }), NOW),
    "47 calls · 26 min",
  );
  assert.strictEqual(
    timelineHead(timelineOf(lines, { calls, earlier: "c1" }), NOW),
    "47 calls · since 10:12",
  );
  assert.strictEqual(
    timelineHead(timelineOf(lines, { calls, callsNotKept: 5 }), NOW),
    "47 calls · kept since 10:12",
  );
  const one = { edits: 1, commands: 0, readsAndSearches: 0, others: 0 };
  assert.strictEqual(
    timelineHead(timelineOf([lineOf()], { calls: one }), NOW),
    "1 call · under 1 min",
  );
});

test("lines the server let go of are said once no question brings any more", () => {
  assert.ok(!lacksEarlier(timelineOf([lineOf()])));
  assert.ok(lacksEarlier(timelineOf([lineOf()], { callsNotKept: 2 })));
  assert.ok(
    !lacksEarlier(timelineOf([lineOf()], { callsNotKept: 2, earlier: "c1" })),
  );
});

test("earlier pages go above the newest lines, the furthest first", () => {
  const [first, second, third] = ["First", "Second", "Third"].map((text) =>
    lineOf({ text }),
  ) as [TimelineLine, TimelineLine, TimelineLine];
  const newest = timelineOf([third], { earlier: "c2" });
  assert.strictEqual(withEarlier(newest, []), newest);

  const joined = withEarlier(newest, [
    { lines: [second], earlier: "c1" },
    { lines: [first], earlier: null },
  ]);
  assert.deepStrictEqual(joined.lines, [first, second, third]);
  assert.strictEqual(joined.earlier, null);
  assert.strictEqual(joined.stamp, newest.stamp);
});
