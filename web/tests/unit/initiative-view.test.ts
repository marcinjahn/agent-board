import assert from "node:assert";
import type { VNode } from "preact";
import { afterEach, beforeEach, test, vi } from "vitest";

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

const figures = (waiting: number, work: number, next: number) => [
  { label: "Waiting for you", value: waiting, forUser: true },
  { label: "In work", value: work },
  { label: "To come", value: next },
];

const local = (hour: number, minute: number) =>
  new Date(2026, 0, 1, hour, minute).toISOString();

const warned = (id: string) => ({
  id,
  status: "completed",
  says: { text: "CI failed", mark: "warn" },
});

beforeEach(() => {
  vi.useFakeTimers({ now: new Date(2026, 0, 1, 16, 0) });
});

afterEach(() => {
  vi.useRealTimers();
});

test("the head names the plan, how many of its phases are completed and how many stand in each group", () => {
  const model = modelOf();
  assert.strictEqual(model.title, "card-index");
  assert.strictEqual(model.count, "0 of 1 completed");
  assert.deepStrictEqual(model.progress, { done: 0, total: 1 });
  assert.deepStrictEqual(model.figures, figures(0, 1, 0));
  assert.deepStrictEqual(model.notes, []);
  assert.strictEqual(model.empty, "No phases in the plan");
});

test("the head has the server's figures until the plan has arrived", () => {
  const groups = { waiting: 1, work: 2, next: 3, completed: 3 };
  assert.deepStrictEqual(modelOf({ groups }, null).figures, figures(1, 2, 3));
  const earlier = modelOf({}, null);
  assert.strictEqual(earlier.count, "3 of 9 completed");
  assert.strictEqual(earlier.figures, null);
  assert.deepStrictEqual(earlier.notes, []);
});

test("a plan that cannot be read says why, since when and whose reading is shown", () => {
  const problem = {
    reason: "PHASES.json is not valid.",
    since: local(14, 5),
    readAt: local(9, 45),
  };
  assert.deepStrictEqual(modelOf({ problem }).notes, [
    { text: "PHASES.json is not valid. since 14:05", tone: "warn" },
    { text: "shows the reading of 09:45", tone: "warn" },
  ]);
  assert.deepStrictEqual(
    modelOf({ problem: { ...problem, since: null, readAt: null } }).notes,
    [{ text: "PHASES.json is not valid.", tone: "warn" }],
  );
});

test("the head says what of the plan was left out", () => {
  const plan = { ...PLAN, leftOut: { entries: 2, fields: 0 } };
  assert.deepStrictEqual(modelOf({}, plan).notes, [
    { text: "2 entries could not be read", tone: "warn" },
  ]);
});

test("the head has one warning, of what could not be read before that of the phases", () => {
  const one = { ...PLAN, phases: [...PLAN.phases, warned("120")] };
  assert.deepStrictEqual(modelOf({}, one).notes, [
    { text: "Phase 120 has a warning", tone: "warn" },
  ]);
  const two = { ...one, phases: [...one.phases, warned("121")] };
  assert.deepStrictEqual(modelOf({}, two).notes, [
    { text: "2 phases have a warning", tone: "warn" },
  ]);
  const unread = { ...two, leftOut: { entries: 0, fields: 1 } };
  assert.deepStrictEqual(modelOf({}, unread).notes, [
    { text: "1 field could not be read", tone: "warn" },
  ]);
});

test("a plan that has not arrived is said to be loading", () => {
  const row = modelOf({}, null).rows.at(-1)!;
  const drawn = view.draw(row, drawingTools().tools) as unknown as Drawn;
  assert.strictEqual(text(drawn), "Loading the plan");
});

test("a phase and a task open under their own keys, with the time of the task drawn", () => {
  const { tools, opened } = drawingTools();
  const [phase] = PLAN.phases;
  const task = {
    id: "1",
    status: "in_progress",
    startedAt: "2026-01-01T11:00:00Z",
  };
  const steps = modelOf(
    {},
    {
      ...PLAN,
      phases: [{ ...phase!, tasks: [task] }],
    },
  ).rows;
  const drawn = steps.map(
    (row) =>
      view.draw(row, tools) as VNode<{ time: unknown; onOpen: () => void }>,
  );

  assert.deepStrictEqual(
    drawn.map(({ props }) => props.time),
    [null, "<2026-01-01T11:00:00Z>"],
  );
  drawn.forEach(({ props }) => props.onOpen());
  assert.deepStrictEqual(opened, ["phase/4", "phase/4/task/1"]);
});
