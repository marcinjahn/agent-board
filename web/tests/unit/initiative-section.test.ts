import assert from "node:assert";
import { test } from "vitest";

import type {
  LeftOut,
  Phase as SentPhase,
  PhaseTask,
} from "../../src/payloads.ts";
import * as section from "../../src/rules/initiative-section.ts";
import type {
  CurrentRow,
  Phase,
  Plan,
  Row,
  Says,
  StepRow,
  Summary,
  Task,
} from "../../src/rules/initiative-section.ts";
import { folds } from "../../src/views.ts";
import type { ChosenFolds } from "../../src/views.ts";
import fixture from "../fixtures/views/initiative.json";

const {
  isSummary,
  isPlan,
  isStepRow,
  lineOf,
  groups,
  taskCountText,
  leftOutText,
  stepMark,
} = section;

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
    current: {
      id: "45",
      title: "The Initiative Section",
      done: 5,
      total: 12,
      split: true,
    },
    currentCount: 1,
    problem: null,
    ...more,
  };
}

const IDLE = summary({ current: null, currentCount: 0 });

/* The rows of a plan of which the head says nothing, with its completed phases unfolded. */
const rows = (plan: Plan, chosen: ChosenFolds = {}): StepRow[] =>
  section
    .rows(IDLE, plan, folds({ completed: true, ...chosen }))
    .filter(isStepRow);

/* The row of a plan's only phase. */
const rowOf = (value: Phase): StepRow => rows(plan(value))[0];

/* What the head says of the phases in progress. */
const currentRow = (
  more: Partial<Summary>,
  plan: Plan | null = null,
): CurrentRow | undefined =>
  section
    .rows(summary(more), plan, folds({}))
    .find((row): row is CurrentRow => row.kind === "current");

const ids = (list: Phase[]) => list.map((p) => p.id);
const waiting = (id: string, waitsFor: string[]) =>
  phase(id, "pending", { waitsFor });
const open = (...phases: Phase[]) => ids(groups(plan(...phases)).open);
const keys = (list: Row[]) => list.map((row) => row.key);
const says = (text: string, mark: string): Says => ({ text, mark });
const grouped = (list: StepRow[]) => list.map(({ id, group }) => [id, group]);

test("a summary of a known shape is accepted, a newer one with more fields too", () => {
  assert.ok(isSummary(summary()));
  assert.ok(isSummary(summary({ current: null, currentCount: 0 })));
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
    summary(malformed({ current: "45" })),
    summary(malformed({ current: { id: 45 } })),
    summary(malformed({ problem: "gone" })),
    summary(malformed({ problem: { reason: "Gone.", readAt: 1 } })),
    summary(malformed({ current: { ...summary().current!, says: "working" } })),
    summary(malformed({ current: { ...summary().current!, changed: 1 } })),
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

test("the line names the phases done and the phase in progress", () => {
  assert.deepStrictEqual(lineOf(summary()), {
    slug: "slug",
    phases: "40 of 52 phases done",
    progress: { done: 40, total: 52 },
    current: {
      id: "45",
      title: "The Initiative Section",
      tasks: "5 of 12 tasks",
      sentence: null,
      tone: null,
      changed: null,
    },
    more: null,
    problem: null,
  });
  const single = summary({ total: 1, counts: { in_progress: 1 } });
  assert.strictEqual(lineOf(single).phases, "0 of 1 phase done");
});

test("the line with no, one and four phases in progress", () => {
  const none = lineOf(summary({ current: null, currentCount: 0 }));
  assert.strictEqual(none.current, null);
  assert.strictEqual(none.more, null);
  assert.strictEqual(lineOf(summary({ currentCount: 1 })).more, null);
  assert.strictEqual(
    lineOf(summary({ currentCount: 4 })).more,
    "and 3 more in progress",
  );
});

test("the line with a problem, with and without phases", () => {
  const problem = {
    reason: "It is gone.",
    since: "2026-01-01T10:00:00Z",
    readAt: "2026-01-01T09:00:00Z",
  };
  const without = lineOf(
    summary({
      problem,
      total: 0,
      counts: {},
      current: null,
      currentCount: 0,
    }),
  );
  assert.strictEqual(without.phases, null);
  assert.strictEqual(without.progress, null);
  assert.deepStrictEqual(without.problem, problem);
  const held = lineOf(summary({ problem }));
  assert.strictEqual(held.phases, "40 of 52 phases done");
  assert.deepStrictEqual(held.problem, problem);
});

test("the head says of the phases in progress which one, how far, its sentence and its last change", () => {
  const current = {
    ...summary().current!,
    says: says("waits for CI: running", "waiting"),
    changed: "2026-01-01T10:00:00Z",
  };
  assert.deepStrictEqual(currentRow({ current, currentCount: 3 }), {
    key: "current",
    kind: "current",
    about:
      "Phase 45: The Initiative Section, 5 of 12 tasks, and 2 more in progress",
    sentence: "waits for CI: running",
    tone: null,
    changed: "2026-01-01T10:00:00Z",
  });
  const warned = { ...current, says: says("CI failed", "warn") };
  assert.strictEqual(currentRow({ current: warned })!.tone, "warn");
  assert.strictEqual(currentRow({ current: null, currentCount: 0 }), undefined);
});

test("the head leaves the title of the phase in progress to its row, once that is there", () => {
  const shown = plan(phase("45", "in_progress"));
  assert.strictEqual(currentRow({}, shown)!.about, "Phase 45, 5 of 12 tasks");
});

test("the head of a phase in progress without a title and without tasks", () => {
  const current = { id: "1", title: null, done: 0, total: 0, split: false };
  const said = currentRow({ current })!;
  assert.strictEqual(said.about, "Phase 1");
  assert.strictEqual(said.sentence, null);
  assert.strictEqual(said.changed, null);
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
    const total = row.more ? Number(/ of (\d+) /.exec(row.more)![1]) : 0;
    assert.strictEqual(listed.length, total, row.key);
  }
  const { current } = session.initiative;
  assert.strictEqual(
    phaseRows.find((row) => row.key === `phase/${current.id}`)!.more,
    `${current.done} of ${current.total} tasks`,
  );
});

test("a phase with an empty list has no count and does not unfold", () => {
  const drawn = rows(plan(phase("1", "in_progress", { tasks: [] })), {
    "phase/1": true,
  });
  assert.strictEqual(drawn.length, 1);
  assert.strictEqual(drawn[0].more, null);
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
  const drawn = (chosen: ChosenFolds) =>
    section.rows(IDLE, value, folds(chosen));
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

  const without = section.rows(IDLE, plan(phase("2")), folds({}));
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
  ["waiting for Phase 4 and 5", "next"],
  ["waiting for Phase 4 to be merged", "next"],
  ["waiting for Phase 4 and 5 to be deployed", "next"],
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
    ["waiting for Task 3 and 4", false],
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

    const current = { ...summary().current!, says: says(text, kind) };
    const said = currentRow({ current })!;
    assert.strictEqual(said.sentence, text);
    assert.strictEqual(said.tone, kind === "warn" ? "warn" : null);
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

test("the age of a phase and of a task, by status", () => {
  const start = "2026-01-01T10:00:00Z";
  const end = "2026-01-01T11:20:00Z";
  const both = { startedAt: start, completedAt: end };
  const started = { word: "started", at: start };
  const finished = { word: "finished", at: end };
  const expected: [
    status: string | null,
    times: Partial<Phase & Task>,
    age: object | null,
  ][] = [
    ["in_progress", { startedAt: start }, started],
    ["in_progress", both, started],
    ["in_progress", { completedAt: end }, null],
    ["in_progress", { startedAt: "soon" }, null],
    ["completed", both, finished],
    ["completed", { completedAt: end }, finished],
    ["completed", { startedAt: start }, null],
    ["completed", { startedAt: start, completedAt: "soon" }, null],
    ["pending", both, null],
    ["on_hold", both, null],
    [null, both, null],
  ];
  for (const [status, times, age] of expected) {
    const value = phase("1", status, {
      ...times,
      tasks: [task("1", status, times)],
    });
    const drawn = rows(plan(value), { "phase/1": true });
    assert.deepStrictEqual(
      drawn.map((row) => row.age),
      [age, age],
      JSON.stringify([status, times]),
    );
  }
});

test("a completed phase that warns, or whose end is only estimated, has no age", () => {
  const ended = "2026-01-01T11:20:00Z";
  const warned = phase("1", "completed", {
    completedAt: ended,
    ended,
    says: says("CI failed", "warn"),
  });
  assert.strictEqual(rowOf(warned).age, null);
  assert.strictEqual(rowOf(phase("1", "completed", { ended })).age, null);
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
    drawn.slice(1).map(({ more, last }) => [more, last]),
    [
      ["sonnet", null],
      ["user", null],
      ["verification · sonnet", "issues found"],
      [null, null],
    ],
  );
});

test("a plan of one phase, and one that has not arrived or is empty", () => {
  const single = rows(plan(phase("1")));
  assert.deepStrictEqual(keys(single), ["phase/1"]);
  assert.strictEqual(single[0].id, "1");
  assert.deepStrictEqual(section.rows(IDLE, null, folds({})), [
    { key: "loading", kind: "loading", text: "Loading the plan" },
  ]);
  assert.deepStrictEqual(keys(section.rows(summary(), null, folds({}))), [
    "current",
    "loading",
  ]);
  assert.deepStrictEqual(section.rows(IDLE, plan(), folds({})), []);
});

test("a plan of 51 phases, none split", () => {
  const phases = Array.from({ length: 51 }, (_, index) =>
    phase(String(index + 1), index < 40 ? "completed" : "pending"),
  );
  const drawn = rows(plan(...phases));
  assert.strictEqual(drawn.length, 51);
  assert.ok(drawn.every((row) => row.more === null && !row.foldable));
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
    more: "sonnet",
    last: null,
    age: null,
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
