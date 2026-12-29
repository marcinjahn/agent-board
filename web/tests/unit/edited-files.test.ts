import assert from "node:assert";
import { test } from "vitest";

import type { TaskTimeline, TimelineLine } from "../../src/payloads.ts";
import { editedFiles } from "../../src/rules/edited-files.ts";
import finished from "../fixtures/payloads/task-timeline-finished.ts";
import off from "../fixtures/payloads/task-timeline-off.ts";
import inWork from "../fixtures/payloads/task-timeline.ts";

const edit = (
  file: string | undefined,
  marks: TimelineLine["marks"] = [],
  count = 1,
): TimelineLine => ({
  kind: "edit",
  at: "2026-03-02T09:00:00.000Z",
  text: "Edited a file",
  marks,
  count,
  ...(file === undefined ? {} : { file }),
});

const withLines = (...lines: TimelineLine[]): TaskTimeline => ({
  ...inWork,
  lines,
});

const count = (...lines: TimelineLine[]) => editedFiles(withLines(...lines));

test("the files of the server's answers are counted once each", () => {
  assert.strictEqual(editedFiles(inWork), 2);
  assert.strictEqual(editedFiles(finished), 1);
  assert.strictEqual(editedFiles(off), null);
});

test("two edits of one path are one file, and no edit is none", () => {
  assert.strictEqual(count(edit("a.ts"), edit("b.ts"), edit("a.ts")), 2);
  assert.strictEqual(count(edit("a.ts", [], 4)), 1);
  assert.strictEqual(count(), 0);
});

test("an edit that was not done, or outside the workspace, does not count", () => {
  for (const mark of ["running", "failed", "denied", "refused"] as const) {
    assert.strictEqual(count(edit("a.ts", [mark])), 0, mark);
    assert.strictEqual(count(edit("a.ts"), edit("b.ts", [mark])), 1, mark);
    assert.strictEqual(count(edit(undefined, [mark])), 0, mark);
  }
  assert.strictEqual(count(edit(undefined, ["outsideWorkspace"])), 0);
});

test("a file that may or may not have been edited makes the number unknown", () => {
  for (const mark of ["interrupted", "unknown", "newer"] as const) {
    assert.strictEqual(count(edit("a.ts", [mark])), null, mark);
    assert.strictEqual(count(edit("a.ts", [mark]), edit("a.ts")), 1, mark);
    assert.strictEqual(count(edit("a.ts"), edit("a.ts", [mark])), 1, mark);
  }
  assert.strictEqual(count(edit("a.ts", ["running"], 3)), null);
});

test("each way for the lines to be incomplete makes the number unknown", () => {
  const whole = withLines(edit("a.ts"));
  assert.strictEqual(editedFiles(whole), 1);
  const because = (...atLeast: TaskTimeline["agents"]["atLeast"]) => ({
    agents: { ...whole.agents, atLeast },
  });
  const broken: Partial<TaskTimeline>[] = [
    { setting: "off" },
    { reports: false },
    { tied: false },
    { callsNotKept: 1 },
    { earlier: {} as TaskTimeline["earlier"] },
    because("notEveryCallReported"),
    because("begunAnew"),
    because("tooManyAgents"),
    { lines: [edit("a.ts"), { ...edit(undefined), kind: "unreadable" }] },
    { lines: [edit("a.ts"), edit(undefined)] },
  ];
  for (const part of broken)
    assert.strictEqual(
      editedFiles({ ...whole, ...part }),
      null,
      JSON.stringify(part),
    );
  assert.strictEqual(editedFiles({ ...whole, ...because("openLaunch") }), 1);
});
