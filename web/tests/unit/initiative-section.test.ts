import assert from "node:assert";
import { onTestFinished, test, vi } from "vitest";

import type {
  LeftOut,
  Phase as SentPhase,
  PhaseTask,
} from "../../src/payloads.ts";
import * as section from "../../src/rules/initiative-section.ts";
import type {
  Phase,
  Plan,
  Row,
  Says,
  StepRow,
  Summary,
  Task,
} from "../../src/rules/initiative-section.ts";
import * as LineParts from "../../src/rules/line-parts.ts";
import type { LinePart } from "../../src/rules/line-parts.ts";
import { folds } from "../../src/views.ts";
import type { ChosenFolds } from "../../src/views.ts";
import fixture from "../fixtures/views/initiative.json";

const {
  isSummary,
  isPlan,
  isStepRow,
  lineOf,
  warnedText,
  groups,
  taskCountText,
  leftOutText,
  stepMark,
} = section;

/* The words as said now, of the real time or of the stood one. */
const partWords = (part: LinePart) => LineParts.partWords(part, Date.now());
const lineWords = (parts: LinePart[]) => LineParts.lineWords(parts, Date.now());

/* What a server may send, though the types rule it out. */
function malformed<Type>(value: unknown): Type {
  return value as Type;
}

function task(
  id: string,
  status: string | null = "pending",
  more: Partial<Task> = {},
): Task & Pick<PhaseTask, "blockedBy"> {
  return {
    id,
    title: `Title ${id}`,
    type: "implementation",
    model: "sonnet",
    status,
    blockedBy: [],
    outcome: null,
    decision: null,
    ...more,
  };
}

type Gated = Pick<SentPhase, "blockedBy" | "upstreamGate">;

function phase(
  id: string,
  status: string | null = "pending",
  more: Partial<Phase & Gated> = {},
): Phase & Gated {
  return {
    id,
    title: `Title ${id}`,
    status,
    blockedBy: [],
    upstreamGate: "none",
    branch: null,
    prUrl: null,
    tasks: null,
    problem: null,
    ...more,
  };
}

function plan(...phases: Phase[]): Plan {
  return { slug: "slug", stamp: "1", problem: null, phases };
}

function summary(more: Partial<Summary> = {}): Summary {
  return {
    slug: "slug",
    stamp: "1",
    total: 52,
    counts: { completed: 40, pending: 11, in_progress: 1 },
    problem: null,
    ...more,
  };
}

/* The rows of a plan with its completed phases unfolded. */
const rows = (plan: Plan, chosen: ChosenFolds = {}): StepRow[] =>
  section.rows(plan, folds({ completed: true, ...chosen })).filter(isStepRow);

/* The row of a plan's only phase. */
const rowOf = (value: Phase): StepRow => rows(plan(value))[0];

const ids = (list: Phase[]) => list.map((p) => p.id);
const waiting = (id: string, waitsFor: string[]) =>
  phase(id, "pending", { waitsFor });
const open = (...phases: Phase[]) => ids(groups(plan(...phases)).open);
const keys = (list: Row[]) => list.map((row) => row.key);
const says = (text: string, mark: string, short?: string): Says =>
  short === undefined ? { text, mark } : { text, mark, short };
/* The parts of the row of a phase's only task. */
const taskPartsOf = (status: string, more: Partial<Task>) =>
  rows(plan(phase("1", "in_progress", { tasks: [task("1", status, more)] })))[1]
    .parts;
/* The count of tasks is the one part of a phase that never breaks. */
const countOf = (row: StepRow): string | null =>
  row.parts.find(({ look }) => look === "whole")?.text ?? null;
const grouped = (list: StepRow[]) => list.map(({ id, group }) => [id, group]);

const GROUPS = { waiting: 1, work: 2, next: 9, completed: 40 };

test("a summary of a known shape is accepted, a newer one with more fields too", () => {
  assert.ok(isSummary(summary()));
  assert.ok(isSummary(summary({ groups: null })));
  assert.ok(isSummary(summary({ groups: GROUPS })));
  assert.ok(isSummary(summary(malformed({ added: { later: true } }))));
});

test("a summary of an unknown shape is refused", () => {
  const { counts, ...uncounted } = summary();
  for (const value of [
    null,
    undefined,
    "slug",
    [],
    {},
    uncounted,
    summary(malformed({ counts: { completed: "40" } })),
    summary(malformed({ total: "52" })),
    summary(malformed({ groups: "40" })),
    summary(malformed({ groups: { waiting: 1, work: 2, next: 9 } })),
    summary(malformed({ groups: { ...GROUPS, completed: "40" } })),
    summary(malformed({ problem: "gone" })),
    summary(malformed({ problem: { reason: "Gone.", readAt: 1 } })),
  ]) {
    assert.ok(!isSummary(value), JSON.stringify(value));
  }
});

test("a plan's shape", () => {
  assert.ok(isPlan(plan()));
  assert.ok(isPlan(plan(phase("1", null, { tasks: [task("1")] }))));
  assert.ok(isPlan({ ...plan(), added: 1 }));
  const split = { splitStartedAt: "2026-01-01T10:00:00Z" };
  assert.ok(isPlan(plan(phase("1", "pending", split))));
  for (const value of [
    null,
    "plan",
    {},
    { ...plan(), phases: null },
    plan(malformed(null)),
    plan(phase(malformed(1))),
    plan(phase("1", "pending", malformed({ title: {} }))),
    plan(phase("1", "pending", malformed({ says: { text: "done" } }))),
    plan(
      phase(
        "1",
        "pending",
        malformed({ says: { ...says("done", "done"), short: 1 } }),
      ),
    ),
    plan(phase("1", "pending", malformed({ leftOut: { entries: 1 } }))),
    plan(phase("1", "pending", malformed({ readAt: 1 }))),
    plan(phase("1", "pending", malformed({ startedAt: 1 }))),
    plan(phase("1", "pending", malformed({ completedAt: 1 }))),
    plan(phase("1", "pending", malformed({ description: {} }))),
    plan(phase("1", "pending", malformed({ ended: 1 }))),
    plan(phase("1", "pending", malformed({ splitStartedAt: 1 }))),
    plan(phase("1", "pending", malformed({ waitsFor: "2" }))),
    plan(phase("1", "pending", malformed({ waitsFor: [2] }))),
    plan(
      phase("1", "pending", {
        tasks: [task("1", "pending", malformed({ says: 1 }))],
      }),
    ),
    { ...plan(), leftOut: 2 },
    plan(phase("1", "pending", malformed({ tasks: {} }))),
    plan(phase("1", "pending", malformed({ tasks: [{}] }))),
  ]) {
    assert.ok(!isPlan(value), JSON.stringify(value));
  }
});

const figures = (waiting: number, work: number, next: number) => [
  { label: "Waiting for you", value: waiting, forUser: true },
  { label: "In work", value: work },
  { label: "To come", value: next },
];

test("the line counts the phases of the drawn plan by their groups, which add up to all of them", () => {
  const value = plan(
    phase("1", "completed"),
    phase("2", "completed"),
    phase("3", "in_progress"),
    phase("4", "in_progress", {
      says: says("waits for you: the decision", "waiting"),
    }),
    phase("5"),
    phase("6"),
    phase("7"),
  );
  assert.deepStrictEqual(lineOf(summary({ groups: GROUPS }), value), {
    slug: "slug",
    count: "2 of 7 completed",
    progress: { done: 2, total: 7 },
    figures: figures(1, 1, 3),
    problem: null,
  });
});

test("the line of a plan whose phases are all in one group keeps every figure", () => {
  const value = plan(phase("1"), phase("2"));
  const line = lineOf(summary(), value);
  assert.strictEqual(line.count, "0 of 2 completed");
  assert.deepStrictEqual(line.figures, figures(0, 0, 2));
});

test("a completed phase that warns is counted in work, and not as completed", () => {
  const value = plan(
    phase("1", "completed"),
    phase("2", "completed", { says: says("CI failed", "warn") }),
  );
  const line = lineOf(summary(), value);
  assert.strictEqual(line.count, "1 of 2 completed");
  assert.deepStrictEqual(line.figures, figures(0, 1, 0));
});

test("before the plan has arrived the line says the server's groups, and without them the completed phases alone", () => {
  const counted = lineOf(summary({ groups: GROUPS }), null);
  assert.strictEqual(counted.count, "40 of 52 completed");
  assert.deepStrictEqual(counted.progress, { done: 40, total: 52 });
  assert.deepStrictEqual(counted.figures, figures(1, 2, 9));

  const earlier = lineOf(summary(), null);
  assert.strictEqual(earlier.count, "40 of 52 completed");
  assert.deepStrictEqual(earlier.progress, { done: 40, total: 52 });
  assert.strictEqual(earlier.figures, null);
});

test("the line with a problem, with and without phases", () => {
  const problem = {
    reason: "It is gone.",
    since: "2026-01-01T10:00:00Z",
    readAt: "2026-01-01T09:00:00Z",
  };
  const without = summary({ problem, total: 0, counts: {} });
  for (const drawn of [null, plan()]) {
    const line = lineOf(without, drawn);
    assert.strictEqual(line.count, null);
    assert.strictEqual(line.progress, null);
    assert.strictEqual(line.figures, null);
    assert.deepStrictEqual(line.problem, problem);
  }
  const held = lineOf(summary({ problem }), null);
  assert.strictEqual(held.count, "40 of 52 completed");
  assert.deepStrictEqual(held.problem, problem);
});

test("the phases that warn are named by their one id, or counted, completed ones too", () => {
  const warns = { says: says("CI failed", "warn") };
  assert.strictEqual(warnedText(plan(phase("1"))), null);
  assert.strictEqual(
    warnedText(plan(phase("120", "completed", warns), phase("121"))),
    "Phase 120 has a warning",
  );
  assert.strictEqual(
    warnedText(
      plan(phase("1", "completed", warns), phase("2", "in_progress", warns)),
    ),
    "2 phases have a warning",
  );
});

test("every task sent is counted, and only completed is done", () => {
  const tasks = [
    "completed",
    "reverted",
    "dropped",
    "pending",
    "odd",
    null,
  ].map((status, index) => task(String(index), status));
  assert.strictEqual(
    taskCountText(phase("1", "pending", { tasks })),
    "1 of 6 tasks",
  );
  assert.strictEqual(
    taskCountText(phase("1", "pending", { tasks: [task("1", "completed")] })),
    "1 of 1 task",
  );
  assert.strictEqual(taskCountText(phase("1")), null);
  assert.strictEqual(taskCountText(phase("1", "pending", { tasks: [] })), null);
});

/* Tasks of which the first `done` are completed. */
const tasksDone = (done: number, total: number) =>
  Array.from({ length: total }, (_, index) =>
    task(String(index + 1), index < done ? "completed" : "pending"),
  );

test("the row of a phase in progress has its done tasks and all of them", () => {
  const ofPhase = (status: string, tasks: Task[] | null, mark?: string) =>
    rowOf(
      phase("1", status, {
        tasks,
        ...(mark ? { says: says("a sentence", mark) } : {}),
      }),
    ).progress;
  assert.deepStrictEqual(ofPhase("in_progress", tasksDone(3, 7)), {
    done: 3,
    total: 7,
  });
  assert.deepStrictEqual(ofPhase("in_progress", tasksDone(2, 2), "waiting"), {
    done: 2,
    total: 2,
  });
  for (const none of [null, []])
    assert.deepStrictEqual(ofPhase("in_progress", none), {
      done: 0,
      total: 0,
    });
  assert.strictEqual(ofPhase("pending", tasksDone(1, 2)), null);
  assert.strictEqual(ofPhase("completed", tasksDone(1, 2), "warn"), null);
  assert.strictEqual(ofPhase("completed", tasksDone(2, 2), "done"), null);
});

test("a row with a bar draws its count without the word, which is still heard", () => {
  const countPart = (status: string) =>
    rowOf(phase("1", status, { tasks: tasksDone(3, 7) })).parts[0];
  assert.strictEqual(partWords(countPart("in_progress")), "3 of 7");
  assert.strictEqual(countPart("in_progress").spoken, "3 of 7 tasks done");
  assert.strictEqual(partWords(countPart("pending")), "3 of 7 tasks");
  assert.strictEqual(countPart("pending").spoken, "3 of 7 tasks done");
});

test("a row's count is of the task rows under it", () => {
  const { detail, session } = fixture;
  const drawn = rows(
    detail,
    Object.fromEntries(detail.phases.map((p) => [`phase/${p.id}`, true])),
  );
  const phaseRows = drawn.filter((row) => row.kind === "phase");
  assert.strictEqual(phaseRows.length, detail.phases.length);
  for (const row of phaseRows) {
    const listed = drawn.filter(
      (other) => other.kind === "task" && other.key.startsWith(`${row.key}/`),
    );
    const count = countOf(row);
    const total = count ? Number(/ of (\d+)/.exec(count)![1]) : 0;
    assert.strictEqual(listed.length, total, row.key);
  }
  const { current } = session.initiative;
  assert.strictEqual(
    countOf(phaseRows.find((row) => row.key === `phase/${current.id}`)!),
    `${current.done} of ${current.total}`,
  );
});

test("a phase with an empty list has no count and does not unfold", () => {
  const drawn = rows(plan(phase("1", "in_progress", { tasks: [] })), {
    "phase/1": true,
  });
  assert.strictEqual(drawn.length, 1);
  assert.strictEqual(countOf(drawn[0]), null);
  assert.strictEqual(drawn[0].foldable, false);
  assert.strictEqual(drawn[0].open, false);
});

test("completed phases are grouped apart", () => {
  const { open, completed } = groups(
    plan(
      phase("1", "completed"),
      phase("2", "reverted"),
      phase("3", "completed"),
      phase("4"),
    ),
  );
  assert.deepStrictEqual(ids(open), ["2", "4"]);
  assert.deepStrictEqual(ids(completed), ["3", "1"]);
});

test("completed phases are listed by their end, the latest first", () => {
  const done = (id: string, ended?: string) =>
    phase(id, "completed", { ended });
  const completed = (...phases: Phase[]) =>
    ids(groups(plan(...phases)).completed);
  const early = "2026-01-01T10:00:00Z";
  const late = "2026-01-02T10:00:00Z";

  assert.deepStrictEqual(
    completed(
      done("1", early),
      done("2", late),
      done("3", "2026-01-01T09:00:00Z"),
    ),
    ["2", "1", "3"],
  );
  assert.deepStrictEqual(
    completed(done("1", late), done("2", early), done("3", late)),
    ["3", "1", "2"],
  );
  assert.deepStrictEqual(
    completed(done("1"), done("2", early), done("3", "soon"), done("4", late)),
    ["4", "2", "3", "1"],
  );
  assert.deepStrictEqual(completed(done("1"), done("2"), done("3")), [
    "3",
    "2",
    "1",
  ]);
});

test("open phases: those that warn, those in progress, then the rest by what they wait for", () => {
  assert.deepStrictEqual(
    open(
      waiting("1", ["missing"]),
      waiting("2", ["6"]),
      waiting("3", []),
      phase("4", "in_progress", { waitsFor: [] }),
      phase("5", "completed", {
        says: says("marked done, but Task 1 is not", "warn"),
      }),
      phase("6", "in_progress", { waitsFor: ["1"] }),
      phase("7", "completed", { says: says("CI failed", "warn") }),
      phase("8", "on_hold", { waitsFor: [] }),
    ),
    ["5", "7", "4", "6", "3", "8", "2", "1"],
  );
});

/* A phase in progress with `done` of `total` tasks done, waiting for nothing. */
const under = (
  id: string,
  done: number,
  total: number,
  more: Partial<Phase> = {},
) =>
  phase(id, "in_progress", {
    waitsFor: [],
    tasks: tasksDone(done, total),
    ...more,
  });

test("phases in progress stand from the one with the most of its tasks done to the one with the least", () => {
  assert.deepStrictEqual(
    open(
      under("1", 1, 12),
      under("2", 3, 5),
      under("3", 5, 6),
      under("4", 2, 3),
      under("5", 199, 200),
      under("6", 2, 2),
    ),
    ["6", "5", "3", "4", "2", "1"],
  );
});

test("phases in progress with equal shares done stand in the file's order", () => {
  assert.deepStrictEqual(
    open(under("1", 1, 2), under("2", 2, 4), under("3", 3, 6)),
    ["1", "2", "3"],
  );
  assert.deepStrictEqual(
    open(under("3", 3, 6), under("2", 2, 4), under("1", 1, 2)),
    ["3", "2", "1"],
  );
  /* Without tasks, none is done. */
  assert.deepStrictEqual(
    open(under("1", 0, 0), under("2", 0, 5), under("3", 0, 0)),
    ["1", "2", "3"],
  );
  assert.deepStrictEqual(open(under("1", 0, 0), under("2", 1, 12)), ["2", "1"]);
});

test("shares that round alike are still told apart", () => {
  assert.deepStrictEqual(open(under("1", 199, 300), under("2", 200, 301)), [
    "2",
    "1",
  ]);
});

test("the phases in progress that wait for the user are ordered by their shares too", () => {
  const asks = { says: says("waits for you: the decision", "waiting") };
  const drawn = rows(
    plan(
      under("1", 1, 4, asks),
      under("2", 1, 3),
      under("3", 3, 4, asks),
      under("4", 1, 2),
    ),
    { "phase/1": false },
  );
  assert.deepStrictEqual(grouped(drawn), [
    ["3", "waiting"],
    ["1", "waiting"],
    ["4", "work"],
    ["2", "work"],
  ]);
});

test("a completed phase that warns stays first, and the pending ones behind those in progress", () => {
  assert.deepStrictEqual(
    open(
      waiting("1", ["2"]),
      under("3", 0, 2),
      waiting("2", []),
      under("4", 1, 2),
      phase("5", "completed", {
        says: says("CI failed", "warn"),
        tasks: tasksDone(1, 1),
      }),
    ),
    ["5", "4", "3", "2", "1"],
  );
});

test("where a phase does not say what it waits for, only those in progress change places", () => {
  const untold = (id: string, done: number, total: number) =>
    under(id, done, total, { waitsFor: undefined });
  const split = phase("2", "pending", {
    says: says("being split into tasks", "running"),
  });
  assert.deepStrictEqual(
    open(untold("1", 1, 4), split, untold("3", 3, 4), phase("4")),
    ["3", "2", "1", "4"],
  );
});

test("phases change places only within their group", () => {
  const drawn = rows(
    plan(
      under("1", 0, 2, {
        waitsFor: undefined,
        says: says("waits for you: the decision", "waiting"),
      }),
      phase("2", "pending", {
        says: says("being split into tasks", "running"),
      }),
      under("3", 1, 2, { waitsFor: undefined }),
    ),
    { "phase/1": false },
  );
  assert.deepStrictEqual(grouped(drawn), [
    ["1", "waiting"],
    ["2", "work"],
    ["3", "work"],
  ]);
});

test("a task that finishes moves its phase up, and a task that is added moves it down", () => {
  const second = (done: number, total: number) =>
    open(under("1", 1, 2), under("2", done, total));
  assert.deepStrictEqual(second(1, 3), ["1", "2"]);
  assert.deepStrictEqual(second(2, 3), ["2", "1"]);
  assert.deepStrictEqual(second(2, 5), ["1", "2"]);
});

test("an open phase that is being split keeps its place", () => {
  const phases = [waiting("1", ["2"]), waiting("2", []), waiting("3", ["1"])];
  const split = phases.map((value) =>
    value.id === "1"
      ? { ...value, splitStartedAt: "2026-01-01T10:00:00Z" }
      : value,
  );
  assert.deepStrictEqual(open(...split), open(...phases));
  assert.deepStrictEqual(open(...split), ["2", "1", "3"]);
});

test("an open phase stands behind the longest chain it waits for", () => {
  assert.deepStrictEqual(
    open(
      waiting("1", ["2", "4"]),
      waiting("2", ["3"]),
      waiting("3", ["4"]),
      waiting("4", []),
      waiting("5", ["4"]),
      waiting("6", []),
    ),
    ["4", "6", "3", "5", "2", "1"],
  );
});

test("a phase in progress or completed ends the chain of what an open phase waits for", () => {
  assert.deepStrictEqual(
    open(
      waiting("1", ["2"]),
      waiting("2", ["3"]),
      waiting("3", []),
      waiting("4", ["5", "6"]),
      phase("5", "in_progress", { waitsFor: ["2"] }),
      phase("6", "completed"),
    ),
    ["5", "3", "2", "4", "1"],
  );
});

test("open phases in or behind a cycle, or behind an unknown phase, come last", () => {
  assert.deepStrictEqual(
    open(
      waiting("1", ["2"]),
      waiting("2", ["3"]),
      waiting("3", ["2"]),
      waiting("4", ["4"]),
      waiting("5", ["6"]),
      waiting("6", ["missing", "8"]),
      waiting("7", ["8"]),
      waiting("8", []),
    ),
    ["8", "7", "1", "2", "3", "4", "5", "6"],
  );
});

test("of phases that share an id, the deepest is waited for", () => {
  assert.deepStrictEqual(
    open(
      waiting("1", ["2"]),
      waiting("2", []),
      waiting("2", ["3"]),
      waiting("3", []),
      waiting("4", ["3"]),
    ),
    ["2", "3", "2", "4", "1"],
  );
});

test("open phases keep the file's order where one does not say what it waits for", () => {
  const warned = phase("3", "completed", { says: says("CI failed", "warn") });
  assert.deepStrictEqual(open(phase("1"), phase("2", "in_progress"), warned), [
    "1",
    "2",
    "3",
  ]);
  assert.deepStrictEqual(
    open(waiting("1", ["2"]), waiting("2", []), phase("4"), warned),
    ["1", "2", "4", "3"],
  );
});

test("a plan of 500 phases in which each waits for all before it is ordered", () => {
  const all = Array.from({ length: 500 }, (_, index) => String(index));
  const phases = all.map((id, index) => waiting(id, all.slice(0, index)));
  assert.deepStrictEqual(open(...phases.reverse()), all);
});

test("the order leaves the plan, the keys and the phase open by default alone", () => {
  const value = plan(
    waiting("1", ["1", "2"]),
    waiting("1", []),
    phase("2", "in_progress", { waitsFor: [], tasks: [task("1")] }),
    phase("3", "completed", { ended: "2026-01-02T10:00:00Z" }),
    phase("2", "in_progress", { waitsFor: [], tasks: [task("1")] }),
    phase("3", "completed", { ended: "2026-01-03T10:00:00Z" }),
  );
  const before = structuredClone(value);
  assert.deepStrictEqual(keys(rows(value)), [
    "phase/2",
    "phase/2/task/1",
    "phase/2#2",
    "phase/1#2",
    "phase/1",
    "phase/3#2",
    "phase/3",
  ]);
  assert.deepStrictEqual(value, before);
});

test("the order by tasks done leaves the plan, the keys and the phase open by default alone", () => {
  const value = plan(under("1", 0, 1), under("2", 1, 2));
  const before = structuredClone(value);
  assert.deepStrictEqual(keys(rows(value)), [
    "phase/2",
    "phase/1",
    "phase/1/task/1",
  ]);
  assert.deepStrictEqual(value, before);
});

test("a completed phase that warns stays among the open ones", () => {
  const done = (id: string) =>
    phase(id, "completed", { says: says("done", "done") });
  const { open, completed } = groups(
    plan(
      done("1"),
      phase("2", "completed", {
        says: says("marked done, but Task 1 is not", "warn"),
      }),
      phase("3"),
      done("4"),
    ),
  );
  assert.deepStrictEqual(ids(open), ["2", "3"]);
  assert.deepStrictEqual(ids(completed).sort(), ["1", "4"]);
});

test("the phases stand by whose turn it is: the user's, in work, to come, completed", () => {
  const value = plan(
    phase("1", "completed", { says: says("done", "done") }),
    phase("2", "pending", {
      waitsFor: ["3"],
      says: says("waiting for Phase 3", "waiting"),
    }),
    phase("3", "in_progress", {
      waitsFor: [],
      says: says("working: Check It", "running"),
    }),
    phase("4", "in_progress", {
      waitsFor: [],
      says: says("waits for you: the decision on the review", "waiting"),
    }),
    phase("5", "completed", { says: says("CI failed", "warn") }),
    phase("6", "pending", { waitsFor: [], says: says("not started", "open") }),
  );
  assert.deepStrictEqual(grouped(rows(value)), [
    ["4", "waiting"],
    ["5", "work"],
    ["3", "work"],
    ["6", "next"],
    ["2", "next"],
    ["1", "completed"],
  ]);
});

test("the completed phases stand under a row with their number, which is folded at first", () => {
  const value = plan(phase("1", "completed"), phase("2"));
  const drawn = (chosen: ChosenFolds) => section.rows(value, folds(chosen));
  const head = {
    key: "completed",
    kind: "completed",
    foldable: true,
    defaultOpen: false,
    count: 1,
  };
  assert.deepStrictEqual(keys(drawn({})), ["phase/2", "completed"]);
  assert.deepStrictEqual(drawn({})[1], { ...head, open: false });

  const unfolded = drawn({ completed: true });
  assert.deepStrictEqual(keys(unfolded), ["phase/2", "completed", "phase/1"]);
  assert.deepStrictEqual(unfolded[1], { ...head, open: true });

  const without = section.rows(plan(phase("2")), folds({}));
  assert.deepStrictEqual(keys(without), ["phase/2"]);
});

test("a completed phase that warns stands first among those in work, wherever the file has it", () => {
  const value = plan(
    phase("1", "in_progress"),
    phase("2", "completed", { says: says("CI failed", "warn") }),
  );
  assert.deepStrictEqual(ids(groups(value).open), ["1", "2"]);
  const drawn = rows(value);
  assert.deepStrictEqual(grouped(drawn), [
    ["2", "work"],
    ["1", "work"],
  ]);
  assert.deepStrictEqual(drawn[0].mark, {
    kind: "warn",
    text: "CI failed",
    forUser: false,
  });
  assert.strictEqual(drawn[0].done, false);
});

/* Every sentence that comes with the mark `waiting`, and where a pending phase with it stands. */
const WAITING_PHASES: [text: string, group: StepRow["group"]][] = [
  ["waits for you: the decision on the review", "waiting"],
  ["waits for you: Look At The Pictures", "waiting"],
  ["waits for you: a permission in the terminal", "waiting"],
  ["waits for CI: running", "work"],
  ["waits for CI: state not known", "work"],
  ["no checks reported yet", "work"],
  ["you did Task 13, but the session has not recorded it", "work"],
  ["you answered Task 14, but the session has not recorded it", "work"],
  ["you did Task 13 and 1 more, but the session has not recorded it", "work"],
  ["waiting for Phases 4 and 5", "next"],
  ["waiting for Phase 4 to be merged", "next"],
  ["waiting for Phases 4 and 5 to be deployed", "next"],
  ["waiting for Phase 4, not split into tasks yet", "next"],
  ["waiting for Phase 4, being split into tasks", "next"],
  ["waiting for Phase 4, its split into tasks is not finished", "next"],
];

test("of the sentences that wait, only one that asks the user puts a phase under what waits for the user", () => {
  for (const [text, group] of WAITING_PHASES) {
    const row = rowOf(phase("1", "pending", { says: says(text, "waiting") }));
    assert.strictEqual(row.group, group, text);
    assert.strictEqual(row.mark.forUser, group === "waiting", text);
  }
});

test("of the sentences that wait, only one that asks the user makes a task the user's", () => {
  const expected: [text: string, forUser: boolean][] = [
    ["waits for you", true],
    ["waits for you: the decision on the review", true],
    ["waits for you: a permission in the terminal", true],
    ["done by you, not recorded", false],
    ["answered by you, not recorded", false],
    ["waits for CI: running", false],
    ["waits for CI: state not known", false],
    ["no checks reported yet", false],
    ["waiting for Tasks 3 and 4", false],
  ];
  for (const [text, forUser] of expected) {
    const tasks = [task("1", "pending", { says: says(text, "waiting") })];
    const [parent, row] = rows(plan(phase("1", "in_progress", { tasks })));
    assert.deepStrictEqual(row.mark, { kind: "waiting", text, forUser });
    assert.strictEqual(row.group, parent.group);
  }
});

test("a step the user did that is not recorded warns only where the server's mark does", () => {
  const text = "you did Task 13, but the session has not recorded it";
  for (const kind of ["warn", "waiting"] as const) {
    const row = rowOf(phase("45", "in_progress", { says: says(text, kind) }));
    assert.deepStrictEqual(row.mark, { kind, text, forUser: false });
    assert.strictEqual(row.group, "work");

    const warned = warnedText(
      plan(phase("45", "in_progress", { says: says(text, kind) })),
    );
    assert.strictEqual(
      warned,
      kind === "warn" ? "Phase 45 has a warning" : null,
    );
  }
});

test("a phase in progress stays among those in work whatever is said of its last sign of life", () => {
  for (const [text, kind] of [
    ["nothing heard for 12\u00a0min · Documents", "other"],
    ["last: Run the page's unit tests", "running"],
  ] as const) {
    const row = rowOf(phase("1", "in_progress", { says: says(text, kind) }));
    assert.strictEqual(row.group, "work", text);
    assert.deepStrictEqual(row.mark, { kind, text, forUser: false });
  }
});

test("a mark that is not known counts as another one, its text as given", () => {
  for (const [sent, kind] of [
    ["done", "done"],
    ["running", "running"],
    ["waiting", "waiting"],
    ["open", "open"],
    ["warn", "warn"],
    ["other", "other"],
    ["a_later_one", "other"],
    ["toString", "other"],
  ]) {
    const step = phase("1", "pending", { says: says("as given", sent) });
    assert.deepStrictEqual(stepMark(step), {
      kind,
      text: "as given",
      forUser: false,
    });
  }
});

test("a phase without a sentence is grouped by its status and says it in words", () => {
  const value = plan(
    phase("1", "completed"),
    phase("2", "in_progress"),
    phase("3", "pending", { blockedBy: ["2"] }),
    phase("4", "on_hold_again"),
    phase("5", null),
  );
  assert.deepStrictEqual(
    rows(value).map(({ id, group, mark }) => [id, group, mark.text]),
    [
      ["2", "work", "in progress"],
      ["3", "next", "pending"],
      ["4", "next", "on hold again"],
      ["5", "next", "no status"],
      ["1", "completed", "completed"],
    ],
  );
  assert.strictEqual(stepMark(task("1", "in_progress")).text, "in progress");
});

test("what was left out is counted", () => {
  const expected: [leftOut: LeftOut | null, text: string | null][] = [
    [null, null],
    [{ entries: 0, fields: 0 }, null],
    [{ entries: 1, fields: 0 }, "1 entry could not be read"],
    [{ entries: 0, fields: 2 }, "2 fields could not be read"],
    [{ entries: 2, fields: 1 }, "2 entries and 1 field could not be read"],
  ];
  for (const [leftOut, text] of expected) {
    assert.strictEqual(leftOutText(leftOut), text);
  }
});

test("the line of a task has its time after its sentence, by status", () => {
  const start = "2026-01-01T10:00:00Z";
  const end = "2026-01-01T11:20:00Z";
  const both = { startedAt: start, completedAt: end };
  const started = { text: "started", at: start };
  const finished = { text: "finished", at: end };
  const other = { text: "as given" };
  const done = { text: "done" };
  const ran = { text: "ran 1 h 20 min", look: "whole" };
  const atOnce = { text: "ran under 1 min", look: "whole" };
  const expected: [
    status: string | null,
    sentence: string,
    times: Partial<Task>,
    parts: object[],
  ][] = [
    ["in_progress", "as given", { startedAt: start }, [other, started]],
    ["in_progress", "as given", both, [other, started]],
    ["in_progress", "as given", { completedAt: end }, [other]],
    ["in_progress", "as given", { startedAt: "soon" }, [other]],
    ["completed", "done", both, [finished, ran]],
    ["completed", "done", { ...both, startedAt: end }, [finished, atOnce]],
    ["completed", "done", { completedAt: end }, [finished]],
    ["completed", "done", { ...both, startedAt: "soon" }, [finished]],
    [
      "completed",
      "done",
      { ...both, startedAt: "2026-01-01T11:20:01Z" },
      [finished],
    ],
    ["completed", "as given", both, [other, finished, ran]],
    ["completed", "done", { startedAt: start }, [done]],
    ["completed", "done", { ...both, completedAt: "soon" }, [done]],
    ["pending", "as given", both, [other]],
    ["pending", "waiting for Task 2", both, [{ text: "waiting for Task 2" }]],
    ["on_hold", "as given", both, [other]],
    [null, "as given", both, [other]],
  ];
  for (const [status, sentence, times, parts] of expected) {
    const one = task("1", status, { ...times, says: says(sentence, "other") });
    const [, drawn] = rows(plan(phase("1", "in_progress", { tasks: [one] })));
    assert.deepStrictEqual(
      drawn.parts,
      [...parts, { text: "sonnet" }],
      JSON.stringify([status, sentence, times]),
    );
  }
});

test("how long a task's step has lasted is named as the step's, ahead of how long the task has run, and both follow the clock", () => {
  vi.useFakeTimers({ now: Date.parse("2026-01-01T12:00:00Z") });
  onTestFinished(() => void vi.useRealTimers());
  const short = "Run the page's unit tests";
  const partsSince = (since: string, startedAt = "2026-01-01T11:40:00Z") =>
    taskPartsOf("in_progress", {
      startedAt,
      says: { text: `${short} · 6\u00a0min`, mark: "running", short, since },
    });
  const parts = partsSince("2026-01-01T11:54:00Z");
  assert.deepStrictEqual(
    parts.map(({ look, alone }) => [look, alone]),
    [
      ["capped", true],
      ["whole", undefined],
      [undefined, undefined],
      [undefined, undefined],
    ],
  );
  const drawn = (list: typeof parts) =>
    list
      .map((part) => partWords(part).replaceAll("\u00a0", " "))
      .filter(Boolean);
  const heard = (list: typeof parts) =>
    lineWords(list).replaceAll("\u00a0", " ");
  assert.deepStrictEqual(drawn(parts), [
    short,
    "this step for 6 min",
    "running for 20 min",
    "sonnet",
  ]);
  assert.strictEqual(
    heard(parts),
    `${short}, this step for 6 min, running for 20 min, sonnet`,
  );
  vi.advanceTimersByTime(60_000);
  assert.deepStrictEqual(drawn(parts), [
    short,
    "this step for 7 min",
    "running for 21 min",
    "sonnet",
  ]);

  const newStep = partsSince("2026-01-01T12:00:30Z");
  assert.deepStrictEqual(drawn(newStep), [
    short,
    "running for 21 min",
    "sonnet",
  ]);
  assert.strictEqual(heard(newStep), `${short}, running for 21 min, sonnet`);
  vi.advanceTimersByTime(60_000);
  assert.strictEqual(
    heard(newStep),
    `${short}, this step for 1 min, running for 22 min, sonnet`,
  );

  const justBegun = partsSince("2026-01-01T12:01:30Z", "2026-01-01T12:01:30Z");
  assert.deepStrictEqual(drawn(justBegun), [short, "running", "sonnet"]);
  assert.strictEqual(heard(justBegun), `${short}, running, sonnet`);
});

test("a task in progress that is not running says when it started", () => {
  vi.useFakeTimers({ now: Date.parse("2026-01-01T12:00:00Z") });
  onTestFinished(() => void vi.useRealTimers());
  for (const mark of ["waiting", "other", "warn"])
    assert.strictEqual(
      lineWords(
        taskPartsOf("in_progress", {
          model: null,
          startedAt: "2026-01-01T08:00:00Z",
          says: says("its session is idle", mark),
        }),
      ).replaceAll("\u00a0", " "),
      "its session is idle, started 4 h ago",
      mark,
    );
  const short = "nothing to do";
  assert.strictEqual(
    lineWords(
      taskPartsOf("in_progress", {
        model: null,
        startedAt: "2026-01-01T08:00:00Z",
        says: {
          ...says(`${short} · 1\u00a0min`, "waiting"),
          short,
          since: "2026-01-01T11:59:00Z",
        },
      }),
    ).replaceAll("\u00a0", " "),
    `${short}, this step for 1 min, started 4 h ago`,
  );
});

test("a task's sentence stands whole where the server does not say since when it lasts", () => {
  const text = "Run the page's unit tests · 6\u00a0min";
  for (const more of [
    {},
    { short: null, since: null },
    { short: "Run the page's unit tests", since: "soon" },
  ])
    assert.deepStrictEqual(
      taskPartsOf("in_progress", {
        model: null,
        says: { text, mark: "running", ...more },
      }),
      [{ text, look: "capped" }],
    );
  vi.useFakeTimers({ now: Date.parse("2026-01-01T12:00:00Z") });
  onTestFinished(() => void vi.useRealTimers());
  assert.strictEqual(
    lineWords(
      taskPartsOf("in_progress", {
        startedAt: "2026-01-01T08:00:00Z",
        says: says(text, "running"),
      }),
    ).replaceAll("\u00a0", " "),
    "Run the page's unit tests · 6 min, running for 4 h, sonnet",
  );
});

test("only the sentence of a task in progress that runs is capped", () => {
  const text = "Run the page's unit tests";
  for (const [status, mark] of [
    ["in_progress", "waiting"],
    ["in_progress", "other"],
    ["pending", "running"],
    ["completed", "done"],
  ])
    assert.deepStrictEqual(
      taskPartsOf(status, { model: null, says: says(text, mark) }),
      [{ text }],
      `${status}, ${mark}`,
    );
});

test("a completed phase that warns, or whose end is only estimated, says no end", () => {
  const ended = "2026-01-01T11:20:00Z";
  const warned = phase("1", "completed", {
    completedAt: ended,
    ended,
    says: says("CI failed", "warn", "CI failed"),
  });
  assert.deepStrictEqual(rowOf(warned).parts, [
    { text: "CI failed", tone: "warn" },
  ]);
  const estimated = phase("1", "completed", {
    ended,
    says: says("done", "done", ""),
  });
  assert.deepStrictEqual(rowOf(estimated).parts, [{ text: "done" }]);
});

test("the line of a phase has its time and the short words of the server", () => {
  const start = "2026-01-01T10:00:00Z";
  const working = { text: "working", since: start };
  const full = "a sentence of the server";
  const expected: [
    status: string,
    mark: string,
    short: string,
    times: Partial<Phase>,
    parts: object[],
  ][] = [
    ["in_progress", "running", "", { startedAt: start }, [working]],
    ["in_progress", "running", "", {}, [{ text: "working" }]],
    [
      "in_progress",
      "running",
      "",
      { startedAt: "soon" },
      [{ text: "working" }],
    ],
    [
      "in_progress",
      "running",
      "not split into tasks yet",
      { startedAt: start },
      [working, { text: "not split into tasks yet" }],
    ],
    [
      "in_progress",
      "waiting",
      "waits for you: Install it",
      { startedAt: start },
      [{ text: "waits for you: Install it", look: "limited" }],
    ],
    [
      "in_progress",
      "warn",
      "nothing has worked on this since 05:09",
      { startedAt: start },
      [{ text: "nothing has worked on this since 05:09", tone: "warn" }],
    ],
    [
      "in_progress",
      "other",
      "its session has ended",
      { startedAt: start },
      [{ text: "its session has ended" }],
    ],
    [
      "pending",
      "waiting",
      "after 117, 122 and 126",
      { startedAt: start },
      [{ text: "after 117, 122 and 126" }],
    ],
    ["pending", "open", "not started", {}, [{ text: "not started" }]],
    [
      "completed",
      "done",
      "",
      { startedAt: start, completedAt: start },
      [{ text: "finished", at: start }],
    ],
    ["completed", "done", "", { startedAt: start }, [{ text: "done" }]],
    ["completed", "done", "", { completedAt: "soon" }, [{ text: "done" }]],
    ["on_hold", "other", "", {}, [{ text: full }]],
  ];
  for (const [status, mark, short, times, parts] of expected) {
    const told = { ...times, says: says(full, mark, short) };
    const name = JSON.stringify([status, mark, short, times]);
    assert.deepStrictEqual(rowOf(phase("1", status, told)).parts, parts, name);
    const tasks = [task("1", "completed"), task("2")];
    const split = rowOf(phase("1", status, { ...told, tasks }));
    const count = {
      text: status === "in_progress" ? "1 of 2" : "1 of 2 tasks",
      spoken: "1 of 2 tasks done",
      look: "whole",
    };
    assert.deepStrictEqual(split.parts, [count, ...parts], name);
  }
});

test("a phase that is being split works since its split began, or says no time at all", () => {
  const startedAt = "2026-01-01T08:00:00Z";
  const splitStartedAt = "2026-01-01T10:00:00Z";
  for (const short of [
    "being split into tasks",
    "its split into tasks is not finished",
  ]) {
    const partsOf = (more: Partial<Phase>, status = "in_progress") =>
      rowOf(
        phase("1", status, {
          startedAt,
          says: says(short, "running", short),
          ...more,
        }),
      ).parts;
    assert.deepStrictEqual(partsOf({ splitStartedAt }), [
      { text: "working", since: splitStartedAt },
      { text: short },
    ]);
    for (const unknown of ["", "soon"])
      assert.deepStrictEqual(partsOf({ splitStartedAt: unknown }), [
        { text: short },
      ]);
    assert.deepStrictEqual(partsOf({ splitStartedAt }, "pending"), [
      { text: short },
    ]);
  }
});

test("an earlier server's phase says its whole sentence, and no time", () => {
  const text = "working: Documents · Run the page's unit tests · 6\u00a0min";
  const times = {
    startedAt: "2026-01-01T10:00:00Z",
    completedAt: "2026-01-01T11:20:00Z",
  };
  for (const [status, mark, tone] of [
    ["in_progress", "running", {}],
    ["in_progress", "waiting", {}],
    ["completed", "done", {}],
    ["completed", "warn", { tone: "warn" }],
  ] as const)
    for (const short of [undefined, null])
      assert.deepStrictEqual(
        rowOf(phase("1", status, { ...times, says: { text, mark, short } }))
          .parts,
        [{ text, ...tone }],
      );
  assert.deepStrictEqual(rowOf(phase("1", "in_progress", times)).parts, [
    { text: "in progress" },
  ]);
  assert.deepStrictEqual(
    rowOf(phase("1", "pending", { says: says("", "open") })).parts,
    [],
  );
});

test("a row is timed where its line says a time", () => {
  const at = "2026-01-01T10:00:00Z";
  const timed = (value: Phase) =>
    rows(plan(value), { "phase/1": true }).map(section.isTimed);
  const working = says("working", "running", "");
  assert.deepStrictEqual(
    timed(
      phase("1", "in_progress", {
        startedAt: at,
        says: working,
        tasks: [task("1", "in_progress", { startedAt: at }), task("2")],
      }),
    ),
    [true, true, false],
  );
  assert.deepStrictEqual(
    timed(
      phase("1", "completed", {
        completedAt: at,
        says: says("done", "done", ""),
      }),
    ),
    [true],
  );
  assert.deepStrictEqual(
    timed(phase("1", "in_progress", { startedAt: "soon", says: working })),
    [false],
  );
});

test("no row holds a description, and one that was remembered as unfolded opens nothing", () => {
  const value = plan(
    phase("1", "in_progress", {
      description: "About the phase.",
      tasks: [task("1", "pending", { description: "About the task." })],
    }),
    phase("2", "pending", { description: "Not split yet." }),
  );
  const drawn = rows(value, {
    completed: true,
    "phase/1/task/1": true,
    "phase/2": true,
  });
  assert.deepStrictEqual(
    drawn.map(({ key, foldable, open }) => [key, foldable, open]),
    [
      ["phase/1", true, true],
      ["phase/1/task/1", false, false],
      ["phase/2", false, false],
    ],
  );
  assert.ok(!JSON.stringify(drawn).includes("About"));
  assert.ok(!JSON.stringify(drawn).includes("Not split yet"));
});

test("a task row says its type unless it is implementation, its model and its outcome", () => {
  const tasks = [
    task("1"),
    task("2", "pending", { type: "user", model: null }),
    task("3", "pending", { type: "verification", outcome: "issues_found" }),
    task("4", "pending", { model: null }),
  ];
  const drawn = rows(plan(phase("1", "in_progress", { tasks })));
  assert.deepStrictEqual(
    drawn.slice(1).map(({ parts }) => parts.map(({ text }) => text)),
    [
      ["pending", "sonnet"],
      ["pending", "user"],
      ["pending", "verification", "sonnet", "issues found"],
      ["pending"],
    ],
  );
});

test("the sentence of a task is one part, whatever it says, and warns where its mark does", () => {
  for (const text of [
    "working: Documents · Run the page's unit tests · 6\u00a0min",
    "last: Run the page's unit tests",
    "nothing heard for 14\u00a0min · Documents",
    "nothing heard for 14\u00a0min · 2 tasks",
    "nothing heard for 14\u00a0min",
    "its session is idle · Documents, and 1 more",
    "its session has ended · Documents",
    "its agent has reported, not recorded yet · 3\u00a0min",
    "waits for you: a permission in the terminal",
    "not started",
    "marked done, but Task 1 is not",
    "later: words of a newer server",
    "takes 6\u00a0min or more",
    "nothing has worked on this since 14:05 · Documents",
  ]) {
    const partsOf = (mark: string) =>
      taskPartsOf("in_progress", { model: null, says: says(text, mark) });
    assert.deepStrictEqual(partsOf("running"), [{ text, look: "capped" }]);
    assert.deepStrictEqual(partsOf("warn"), [{ text, tone: "warn" }]);
  }
});

test("a task whose sentence is empty begins with what follows it", () => {
  const tasks = [task("1", "pending", { says: says("", "open") })];
  assert.deepStrictEqual(
    rows(plan(phase("1", "in_progress", { tasks })))[1].parts,
    [{ text: "sonnet" }],
  );
});

test("a plan of one phase, and one that has not arrived or is empty", () => {
  const single = rows(plan(phase("1")));
  assert.deepStrictEqual(keys(single), ["phase/1"]);
  assert.strictEqual(single[0].id, "1");
  assert.deepStrictEqual(section.rows(null, folds({})), [
    { key: "loading", kind: "loading", text: "Loading the plan" },
  ]);
  assert.deepStrictEqual(section.rows(plan(), folds({})), []);
});

test("a plan of 51 phases, none split", () => {
  const phases = Array.from({ length: 51 }, (_, index) =>
    phase(String(index + 1), index < 40 ? "completed" : "pending"),
  );
  const drawn = rows(plan(...phases));
  assert.strictEqual(drawn.length, 51);
  assert.ok(drawn.every((row) => countOf(row) === null && !row.foldable));
  assert.strictEqual(drawn[0].key, "phase/41");
  assert.deepStrictEqual(
    [drawn[11].key, drawn[11].group],
    ["phase/40", "completed"],
  );
});

test("the first phase in progress is unfolded, its tasks right after it", () => {
  const split = (id: string) =>
    phase(id, "in_progress", { tasks: [task("1", "completed"), task("2")] });
  const drawn = rows(plan(split("1"), split("2")));
  assert.deepStrictEqual(keys(drawn), [
    "phase/1",
    "phase/1/task/1",
    "phase/1/task/2",
    "phase/2",
  ]);
  assert.deepStrictEqual(drawn[2], {
    key: "phase/1/task/2",
    kind: "task",
    group: "work",
    foldable: false,
    open: false,
    defaultOpen: false,
    id: "2",
    title: "Title 2",
    mark: { kind: "other", text: "pending", forUser: false },
    done: false,
    progress: null,
    parts: [{ text: "pending" }, { text: "sonnet" }],
  });
});

test("keys stay apart for repeated ids and ids with separators", () => {
  const tasks = [task("a"), task("a")];
  const drawn = rows(
    plan(
      phase("1", "in_progress", { tasks }),
      phase("1", "pending"),
      phase("1#2", "pending"),
      phase("1/task/a", "pending"),
      phase("__proto__", "pending"),
    ),
  );
  assert.deepStrictEqual(keys(drawn), [
    "phase/1",
    "phase/1/task/a",
    "phase/1/task/a#2",
    "phase/1#2",
    "phase/1%232",
    "phase/1%2Ftask%2Fa",
    "phase/__proto__",
  ]);
});

test("a phase that completes folds its tasks, unless the reader unfolded them", () => {
  const at = (status: string) =>
    plan(phase("1", status, { tasks: [task("1")] }), phase("2"));

  assert.ok(rows(at("in_progress"))[0].open);
  assert.deepStrictEqual(keys(rows(at("completed"))), ["phase/2", "phase/1"]);
  assert.deepStrictEqual(keys(rows(at("completed"), { "phase/1": true })), [
    "phase/2",
    "phase/1",
    "phase/1/task/1",
  ]);
  assert.deepStrictEqual(keys(rows(at("in_progress"), { "phase/1": false })), [
    "phase/1",
    "phase/2",
  ]);
});
