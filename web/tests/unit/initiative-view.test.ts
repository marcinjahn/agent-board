import assert from "node:assert";
import type { VNode } from "preact";
import { test } from "vitest";

import type { Plan, Summary } from "../../src/rules/initiative-section.ts";
import view from "../../src/views/initiative.ts";
import type { StepTools } from "../../src/views/initiative.ts";
import { folds } from "../../src/views.ts";

type Drawn = { tag: string; class?: string; children: (Drawn | string)[] };

/* Draws elements as plain objects, a time as its own text, and keeps the keys of opened steps. */
function drawingTools() {
  const opened: string[] = [];
  const tools = {
    element: (
      tag: string,
      props: { class?: string; text?: string },
      ...children: (Drawn | string | null)[]
    ) => ({
      tag,
      class: props.class,
      children: [props.text, ...children].filter(Boolean),
    }),
    time: (at: string) => `<${at}>`,
    openStep: (key: string) => opened.push(key),
  } as unknown as StepTools;
  return { tools, opened };
}

const text = (node: Drawn | string): string =>
  typeof node === "string" ? node : node.children.map(text).join("");

const SUMMARY: Summary = {
  slug: "card-index",
  stamp: "1",
  total: 9,
  counts: { completed: 3, in_progress: 1, pending: 5 },
  current: { id: "4", title: "Scan", done: 1, total: 2, split: true },
  currentCount: 1,
  problem: null,
};

const PLAN: Plan = {
  slug: "card-index",
  stamp: "1",
  phases: [
    {
      id: "4",
      title: "Scan",
      status: "in_progress",
      startedAt: "2026-01-01T10:00:00Z",
      tasks: [{ id: "1", title: "Sort the cards" }],
    },
  ],
};

const modelOf = (more: Partial<Summary> = {}, plan: Plan | null = PLAN) =>
  view.model({ ...SUMMARY, ...more }, plan, folds({}));

/* The lines that the head draws of the phases in progress. */
function currentLines(more: Partial<Summary>): string[] {
  const row = modelOf(more).rows.find(({ kind }) => kind === "current")!;
  const drawn = view.draw(row, drawingTools().tools) as unknown as Drawn;
  return drawn.children.map(text);
}

test("the head names the plan and how many of its phases are done", () => {
  const { title, count, progress, notes, empty } = modelOf();
  assert.strictEqual(title, "card-index");
  assert.strictEqual(count, "3 of 9 phases done");
  assert.deepStrictEqual(progress, { done: 3, total: 9 });
  assert.deepStrictEqual(notes, []);
  assert.strictEqual(empty, "No phases in the plan");
});

test("a plan that cannot be read says why, since when and whose reading is shown", () => {
  const problem = {
    reason: "PHASES.json is not valid.",
    since: "2026-01-01T10:00:00Z",
    readAt: "2026-01-01T09:00:00Z",
  };
  assert.deepStrictEqual(modelOf({ problem }).notes, [
    { text: "PHASES.json is not valid.", tone: "warn", since: problem.since },
    { text: "shows the reading of", tone: "warn", since: problem.readAt },
  ]);
  assert.strictEqual(
    modelOf({ problem: { ...problem, readAt: null } }).notes!.length,
    1,
  );
});

test("the head says what of the plan was left out", () => {
  const plan = { ...PLAN, leftOut: { entries: 2, fields: 0 } };
  assert.deepStrictEqual(modelOf({}, plan).notes, [
    { text: "2 entries could not be read", tone: "warn" },
  ]);
});

test("the phases in progress take two lines at most", () => {
  const current = SUMMARY.current!;
  const says = { text: "working: Sort the cards", mark: "running" };
  const changed = "2026-01-01T11:00:00Z";

  assert.deepStrictEqual(
    currentLines({ current: { ...current, says, changed }, currentCount: 3 }),
    [
      "Phase 4, 1 of 2 tasks, and 2 more in progress",
      `working: Sort the cards · files last changed <${changed}>`,
    ],
  );
  assert.deepStrictEqual(currentLines({ current: { ...current, changed } }), [
    "Phase 4, 1 of 2 tasks",
    `files last changed <${changed}>`,
  ]);
  assert.deepStrictEqual(currentLines({}), ["Phase 4, 1 of 2 tasks"]);
});

test("a plan that has not arrived is said to be loading", () => {
  const row = modelOf({}, null).rows.at(-1)!;
  const drawn = view.draw(row, drawingTools().tools) as unknown as Drawn;
  assert.strictEqual(text(drawn), "Loading the plan");
});

test("a phase and a task open under their own keys, with the time of the phase drawn", () => {
  const { tools, opened } = drawingTools();
  const steps = modelOf().rows.filter(({ kind }) => kind !== "current");
  const drawn = steps.map(
    (row) =>
      view.draw(row, tools) as VNode<{ time: unknown; onOpen: () => void }>,
  );

  assert.deepStrictEqual(
    drawn.map(({ props }) => props.time),
    ["<2026-01-01T10:00:00Z>", null],
  );
  drawn.forEach(({ props }) => props.onOpen());
  assert.deepStrictEqual(opened, ["phase/4", "phase/4/task/1"]);
});
