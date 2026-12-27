import assert from "node:assert";
import { test } from "vitest";

import type {
  LeftOut,
  Phase as SentPhase,
  PhaseTask,
} from "../../src/payloads.ts";
import * as section from "../../src/rules/initiative-section.ts";
import type {
  Mark,
  Phase,
  PhaseRow,
  Plan,
  Row,
  Says,
  Summary,
  Task,
  TaskRow,
} from "../../src/rules/initiative-section.ts";
import view from "../../src/views/initiative.ts";
import { folds } from "../../src/views.ts";
import type { ChosenFolds, ViewTools } from "../../src/views.ts";
import fixture from "../fixtures/views/initiative.json";

const {
  isSummary,
  isPlan,
  lineOf,
  groups,
  taskCountText,
  leftOutText,
  stepMark,
  prItem,
} = section;

/* A row of any kind. */
type AnyRow = { key: string; kind: Row["kind"] } & Partial<
  Omit<PhaseRow & Omit<TaskRow, "kind">, "key" | "kind"> & {
    text: string;
    label: string;
    count: number;
  }
>;

const rows = (
  plan: Plan | null,
  chosen: ChosenFolds,
  items: unknown,
): AnyRow[] => section.rows(plan, folds(chosen), items);

/* What a server may send, though the types rule it out. */
function malformed<Type>(value: unknown): Type {
  return value as Type;
}

const URL = "https://github.com/example-owner/example-repo/pull/42";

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

const ids = (list: Phase[]) => list.map((p) => p.id);
const waiting = (id: string, waitsFor: string[]) => phase(id, "pending", { waitsFor });
const open = (...phases: Phase[]) => ids(groups(plan(...phases)).open);
const keys = (list: AnyRow[]) => list.map((row) => row.key);
const says = (text: string, mark: string): Says => ({ text, mark });
const words = (mark: Mark) => `${mark.kind} ${mark.sign} ${mark.text}`;

/* What a drawing says, its times as `<time>` and its links as their label and address. */
const tools = malformed<ViewTools>({
  element: (tag: string, props: { text?: string }, ...children: unknown[]) => [props.text, children],
  chip: (tone: string | undefined, text: string, sign?: string) => [tone, sign, text].filter(Boolean).join(" "),
  time: (iso: string) => `<${iso}>`,
  link: (href: string | null, label: string) => `${label} -> ${href}`,
  pullRequestChips: (prState: string) => prState,
  row: (options: object, name: unknown, facts: unknown = []) => facts,
});
const drawingOf = (row: AnyRow) =>
  view.draw(row as Parameters<typeof view.draw>[0], tools);
const said = (drawing: unknown): unknown[] => [drawing].flat(Infinity).filter(Boolean);
const facts = (value: Phase, items?: unknown) =>
  said(drawingOf(rows(plan(value), {}, items)[0]));
const notes = (more: Partial<Summary>, detail: Plan | null = null) =>
  view.model({ initiative: summary(more), items: [] }, detail, folds({})).notes;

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
    summary(
      malformed({ current: { ...summary().current!, says: "working" } }),
    ),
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
      text: "Phase 45: The Initiative Section, 5 of 12 tasks",
      tone: null,
      changed: null,
    },
    more: null,
    problem: null,
  });
});

test("the line says what the phase in progress says", () => {
  const current = {
    ...summary().current!,
    says: says("waits for CI: running", "waiting"),
    changed: "2026-01-01T10:00:00Z",
  };
  assert.deepStrictEqual(lineOf(summary({ current })).current, {
    text: "Phase 45: The Initiative Section, 5 of 12 tasks, waits for CI: running",
    tone: null,
    changed: "2026-01-01T10:00:00Z",
  });
  const warned = { ...current, says: says("CI failed", "warn") };
  assert.strictEqual(lineOf(summary({ current: warned })).current!.tone, "warn");
});

test("the line with a single phase, not split, without a title", () => {
  const line = lineOf(
    summary({
      total: 1,
      counts: { in_progress: 1 },
      current: {
        id: "1",
        title: null,
        done: 0,
        total: 0,
        split: false,
        says: says("in progress, not split into tasks yet", "running"),
      },
    }),
  );
  assert.strictEqual(line.phases, "0 of 1 phase done");
  assert.strictEqual(
    line.current!.text,
    "Phase 1, in progress, not split into tasks yet",
  );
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
  assert.strictEqual(
    taskCountText(phase("1", "pending", { tasks: [] })),
    null,
  );
});

test("a row's count is of the task rows under it", () => {
  const { detail, session } = fixture;
  const unfolded = Object.fromEntries(
    detail.phases.map((p) => [`phase/${p.id}`, true]),
  );
  const drawn = rows(detail, { ...unfolded, completed: true }, []);
  const phaseRows = drawn.filter((row) => row.kind === "phase");
  assert.strictEqual(phaseRows.length, detail.phases.length);
  for (const row of phaseRows) {
    const listed = drawn.filter(
      (other) => other.kind === "task" && other.key.startsWith(`${row.key}/`),
    );
    const total = row.tasks ? Number(/ of (\d+) /.exec(row.tasks)![1]) : 0;
    assert.strictEqual(listed.length, total, row.key);
  }
  const { current } = session.initiative;
  assert.strictEqual(
    phaseRows.find((row) => row.key === `phase/${current.id}`)!.tasks,
    `${current.done} of ${current.total} tasks`,
  );
});

test("a phase with an empty list has no count and does not unfold", () => {
  const drawn = rows(
    plan(phase("1", "in_progress", { tasks: [] })),
    { "phase/1": true },
    [],
  );
  assert.strictEqual(drawn.length, 1);
  assert.strictEqual(drawn[0].tasks, null);
  assert.strictEqual(drawn[0].foldable, false);
  assert.strictEqual(drawn[0].open, false);
});

test("completed phases are grouped apart", () => {
  const grouped = groups(
    plan(
      phase("1", "completed"),
      phase("2", "reverted"),
      phase("3", "completed"),
      phase("4"),
    ),
  );
  assert.deepStrictEqual(
    grouped.open.map((p) => p.id),
    ["2", "4"],
  );
  assert.deepStrictEqual(
    grouped.completed.map((p) => p.id),
    ["3", "1"],
  );
});

test("the row of the completed phases has a label and their number", () => {
  const completed = rows(
    plan(phase("1", "completed"), phase("2", "completed"), phase("3")),
    {},
    [],
  ).at(-1)!;
  assert.strictEqual(completed.key, "completed");
  assert.strictEqual(completed.label, "Completed phases");
  assert.strictEqual(completed.count, 2);
  assert.strictEqual(completed.open, false);
});

test("completed phases are listed by their end, the latest first", () => {
  const done = (id: string, ended?: string) => phase(id, "completed", { ended });
  const completed = (...phases: Phase[]) => ids(groups(plan(...phases)).completed);
  const early = "2026-01-01T10:00:00Z";
  const late = "2026-01-02T10:00:00Z";

  assert.deepStrictEqual(
    completed(done("1", early), done("2", late), done("3", "2026-01-01T09:00:00Z")),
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
  assert.deepStrictEqual(completed(done("1"), done("2"), done("3")), ["3", "2", "1"]);
});

test("open phases: those that warn, those in progress, then the rest by what they wait for", () => {
  assert.deepStrictEqual(
    open(
      waiting("1", ["missing"]),
      waiting("2", ["6"]),
      waiting("3", []),
      phase("4", "in_progress", { waitsFor: [] }),
      phase("5", "completed", { says: says("marked done, but Task 1 is not", "warn") }),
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
    value.id === "1" ? { ...value, splitStartedAt: "2026-01-01T10:00:00Z" } : value,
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
  assert.deepStrictEqual(
    open(phase("1"), phase("2", "in_progress"), warned),
    ["1", "2", "3"],
  );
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
  assert.deepStrictEqual(keys(rows(value, { completed: true }, [])), [
    "phase/2",
    "phase/2/task/1",
    "phase/2#2",
    "phase/1#2",
    "phase/1",
    "completed",
    "phase/3#2",
    "phase/3",
  ]);
  assert.deepStrictEqual(value, before);
});

test("a completed phase that warns stays among the open ones", () => {
  const done = (id: string) =>
    phase(id, "completed", { says: says("done", "done") });
  const grouped = groups(
    plan(
      done("1"),
      phase("2", "completed", {
        says: says("marked done, but Task 1 is not", "warn"),
      }),
      phase("3"),
      done("4"),
    ),
  );
  assert.deepStrictEqual(
    grouped.open.map((p) => p.id),
    ["2", "3"],
  );
  assert.deepStrictEqual(
    grouped.completed.map((p) => p.id).sort(),
    ["1", "4"],
  );
});

test("each mark has its sign, and its text is the one given", () => {
  const expected = [
    ["done", "done ✓ as given"],
    ["running", "running ◐ as given"],
    ["waiting", "waiting ‖ as given"],
    ["open", "open ○ as given"],
    ["warn", "warn ! as given"],
    ["other", "other • as given"],
    ["a_later_one", "other • as given"],
    ["toString", "other • as given"],
  ];
  for (const [mark, drawn] of expected) {
    const step = phase("1", "pending", { says: says("as given", mark) });
    assert.strictEqual(words(stepMark(step)), drawn);
  }
  const warned = phase("1", "pending", { says: says("CI failed", "warn") });
  assert.strictEqual(facts(warned)[0], "warn ! CI failed");
});

test("a step the user did that is not recorded, on the phase's row and the line", () => {
  const text = "you did Task 13, but the session has not recorded it";
  const expected: [mark: string, chip: string, tone: string | null][] = [
    ["warn", `warn ! ${text}`, "warn"],
    ["waiting", `warn ‖ ${text}`, null],
  ];
  for (const [mark, chip, tone] of expected) {
    const step = phase("45", "in_progress", { says: says(text, mark) });
    assert.strictEqual(facts(step)[0], chip);

    const current = { ...summary().current!, says: says(text, mark) };
    const line = `Phase 45: The Initiative Section, 5 of 12 tasks, ${text}`;
    assert.deepStrictEqual(lineOf(summary({ current })).current, {
      text: line,
      tone,
      changed: null,
    });
    assert.deepStrictEqual(notes({ current }), [
      { text: line, tone, since: null },
    ]);
  }
});

test("a step the user did that is not recorded, on the task's row", () => {
  const signs = { warn: "!", waiting: "‖" };
  for (const text of [
    "done by you, not recorded",
    "answered by you, not recorded",
  ]) {
    for (const [mark, sign] of Object.entries(signs)) {
      const tasks = [
        task("13", "pending", {
          type: "user",
          model: null,
          says: says(text, mark),
        }),
      ];
      const drawn = rows(plan(phase("1", "in_progress", { tasks })), {}, [])[1];
      assert.deepStrictEqual(said(drawingOf(drawn)), [
        `warn ${sign} ${text}`,
        "user",
      ]);
    }
  }
});

test("a step without a sentence shows its status as written", () => {
  const expected: [status: string | null, drawn: string][] = [
    ["completed", "other • completed"],
    ["in_progress", "other • in progress"],
    ["on_hold_again", "other • on hold again"],
    [null, "other • no status"],
  ];
  for (const [status, drawn] of expected) {
    assert.strictEqual(words(stepMark(phase("1", status))), drawn);
    assert.strictEqual(words(stepMark(task("1", status))), drawn);
  }
  const waiting = phase("1", "pending", { blockedBy: ["2"] });
  assert.strictEqual(words(stepMark(waiting)), "other • pending");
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

test("a phase row's hints: what was left out, the problem and the times", () => {
  const unread = phase("1", "in_progress", {
    says: says("TASKS.json is not valid.", "warn"),
    problem: "TASKS.json is not valid.",
    problemSince: "since",
    readAt: "read",
    changed: "changed",
    leftOut: { entries: 2, fields: 1 },
  });
  assert.deepStrictEqual(facts(unread), [
    "warn ! TASKS.json is not valid.",
    "2 entries and 1 field could not be read",
    "first seen ",
    "<since>",
    "shows the reading of ",
    "<read>",
    "files last changed ",
    "<changed>",
  ]);
  const finished = phase("1", "pending", {
    says: says("not started", "open"),
    changed: "changed",
  });
  assert.deepStrictEqual(facts(finished), ["○ not started"]);
  assert.deepStrictEqual(
    facts(phase("1", "pending", { problem: "Too large." })),
    ["• pending", "Too large."],
  );
});

test("a phase being split says since when, before its other times", () => {
  const split = "2026-01-01T10:00:00Z";
  const start = "2026-01-01T09:00:00Z";
  const waitingToStart = phase("1", "pending", {
    says: says("not started, being split into tasks", "open"),
    splitStartedAt: split,
  });
  assert.deepStrictEqual(facts(waitingToStart), [
    "○ not started, being split into tasks",
    "split started ",
    `<${split}>`,
  ]);

  const running = phase("1", "in_progress", {
    says: says("in progress, being split into tasks", "running"),
    leftOut: { entries: 0, fields: 1 },
    readAt: "read",
    startedAt: start,
    changed: "changed",
    splitStartedAt: split,
  });
  assert.deepStrictEqual(facts(running), [
    "accent ◐ in progress, being split into tasks",
    "1 field could not be read",
    "shows the reading of ",
    "<read>",
    "split started ",
    `<${split}>`,
    "started ",
    `<${start}>`,
    "files last changed ",
    "<changed>",
  ]);

  for (const more of [{}, { splitStartedAt: "soon" }]) {
    const value = phase("1", "pending", { says: says("not started", "open"), ...more });
    assert.deepStrictEqual(facts(value), ["○ not started"], JSON.stringify(more));
  }
});

test("the times a phase and a task show, by status", () => {
  const start = "2026-01-01T10:00:00Z";
  const end = "2026-01-01T11:20:00Z";
  const both = { startedAt: start, completedAt: end };
  const started = ["started ", `<${start}>`];
  const finished = ["finished ", `<${end}>`];
  const expected: [status: string | null, times: Partial<Phase & Task>, shown: string[]][] = [
    ["in_progress", { startedAt: start }, started],
    ["in_progress", both, started],
    ["in_progress", { completedAt: end }, []],
    ["in_progress", { startedAt: "soon" }, []],
    ["completed", both, [...finished, ", ran 1 h 20 min"]],
    ["completed", { completedAt: end }, finished],
    ["completed", { completedAt: end, startedAt: "soon" }, finished],
    ["completed", { startedAt: end, completedAt: start }, ["finished ", `<${start}>`]],
    ["completed", { startedAt: start }, []],
    ["completed", { startedAt: start, completedAt: "soon" }, []],
    ["pending", both, []],
    ["on_hold", both, []],
    [null, both, []],
  ];
  for (const [status, times, shown] of expected) {
    const where = JSON.stringify([status, times]);
    const chosen = { completed: true, "phase/1": true };
    const value = phase("1", status, {
      ...times,
      tasks: [task("1", status, { ...times, model: null })],
    });
    const drawn = rows(plan(value), chosen, []);
    const ofKind = (kind: Row["kind"]) =>
      said(drawingOf(drawn.find((row) => row.kind === kind)!));
    assert.deepStrictEqual(ofKind("phase").slice(2), shown, where);
    assert.deepStrictEqual(ofKind("task").slice(1), shown, where);
  }
});

test("a completed phase that warns, or whose end is only estimated, shows no finish", () => {
  const times = {
    startedAt: "2026-01-01T10:00:00Z",
    completedAt: "2026-01-01T11:20:00Z",
    ended: "2026-01-01T11:20:00Z",
  };
  const warned = phase("1", "completed", { ...times, says: says("CI failed", "warn") });
  assert.deepStrictEqual(facts(warned), ["warn ! CI failed"]);

  const estimated = phase("1", "completed", { ended: times.ended });
  const drawn = rows(plan(estimated), { completed: true }, []);
  assert.deepStrictEqual(said(drawingOf(drawn[1])), ["• completed"]);
});

test("a description is in an opened row alone, as its last fact", () => {
  const value = plan(
    phase("1", "pending", {
      description: "About the <b>phase</b>.",
      tasks: [task("1", "pending", { description: "About the task." }), task("2")],
    }),
    phase("2", "pending", { description: "Not split yet." }),
    phase("3"),
  );
  const of = (chosen: ChosenFolds) =>
    rows(value, chosen, []).map((row) => [row.key, row.foldable, row.open, row.description]);

  assert.deepStrictEqual(of({}), [
    ["phase/1", true, false, null],
    ["phase/2", true, false, null],
    ["phase/3", false, false, null],
  ]);
  assert.deepStrictEqual(of({ "phase/1": true }), [
    ["phase/1", true, true, "About the <b>phase</b>."],
    ["phase/1/task/1", true, false, null],
    ["phase/1/task/2", false, false, null],
    ["phase/2", true, false, null],
    ["phase/3", false, false, null],
  ]);
  const all = {
    "phase/1": true,
    "phase/1/task/1": true,
    "phase/1/task/2": true,
    "phase/2": true,
    "phase/3": true,
  };
  assert.deepStrictEqual(of(all), [
    ["phase/1", true, true, "About the <b>phase</b>."],
    ["phase/1/task/1", true, true, "About the task."],
    ["phase/1/task/2", false, false, null],
    ["phase/2", true, true, "Not split yet."],
    ["phase/3", false, false, null],
  ]);
  const lastFacts = rows(value, all, []).map((row) => said(drawingOf(row)).at(-1));
  assert.deepStrictEqual(lastFacts, [
    "About the <b>phase</b>.",
    "About the task.",
    "sonnet",
    "Not split yet.",
    "• pending",
  ]);
});

test("a commit is linked where there is no pull request", () => {
  const sha = "0123456789abcdef0123456789abcdef01234567";
  const commitUrl = `https://github.com/example-owner/example-repo/commit/${sha}`;
  const draw = (more: Partial<Phase>) =>
    rows(plan(phase("1", "pending", { branch: "topic", ...more })), {}, [])[0];

  const pushed = draw({ commitUrl });
  assert.strictEqual(pushed.branch, "topic");
  assert.deepStrictEqual(pushed.commit, {
    label: "example-owner/example-repo@0123456",
    href: commitUrl,
  });
  assert.strictEqual(draw({ commitUrl, prUrl: URL }).commit, null);
  assert.strictEqual(draw({ commitUrl: "javascript:alert(1)" }).commit, null);
});

test("a task row shows its type unless it is implementation, and a model it has", () => {
  const tasks = [
    task("1"),
    task("2", "pending", { type: "user", model: null }),
    task("3", "pending", { type: "verification" }),
  ];
  const drawn = rows(plan(phase("1", "in_progress", { tasks })), {}, []);
  assert.deepStrictEqual(
    drawn.slice(1).map((row) => [row.type, row.model]),
    [
      [null, "sonnet"],
      ["user", null],
      ["verification", "sonnet"],
    ],
  );
});

test("the notes under the line: the sentence, the times and what was left out", () => {
  const current = {
    ...summary().current!,
    says: says("CI failed", "warn"),
    changed: "changed",
  };
  const problem = { reason: "It is gone.", since: "since", readAt: "read" };
  const detail = { ...plan(), leftOut: { entries: 1, fields: 0 } };

  assert.deepStrictEqual(notes({ current, problem }, detail), [
    {
      text: "Phase 45: The Initiative Section, 5 of 12 tasks, CI failed, files last changed",
      tone: "warn",
      since: "changed",
    },
    { text: "It is gone.", tone: "warn", since: "since" },
    { text: "shows the reading of", tone: "warn", since: "read" },
    { text: "1 entry could not be read", tone: "warn" },
  ]);
  assert.deepStrictEqual(notes({}), [
    {
      text: "Phase 45: The Initiative Section, 5 of 12 tasks",
      tone: null,
      since: null,
    },
  ]);
});

test("a pr item belongs to the phase with its address", () => {
  const linked = phase("1", "in_progress", { prUrl: URL });
  const item = { id: "a", kind: "pr", url: URL };
  assert.strictEqual(prItem(linked, [null, item]), item);
  const slashed = { ...item, url: `${URL}/` };
  assert.strictEqual(prItem(linked, [slashed]), slashed);
  assert.strictEqual(prItem({ ...linked, prUrl: `${URL}/` }, [item]), item);
  assert.strictEqual(prItem(linked, [{ ...item, kind: "todo" }]), null);
  assert.strictEqual(prItem(linked, [{ ...item, url: `${URL}0` }]), null);
  assert.strictEqual(prItem(linked, undefined), null);
  assert.strictEqual(prItem(phase("1"), [item]), null);
  assert.strictEqual(
    prItem(linked, [{ ...item, status: "dropped" }, slashed]),
    slashed,
  );
});

test("a phase row shows its pull request, else its branch", () => {
  const draw = (more: Partial<Phase>, items: unknown[] = []) =>
    rows(plan(phase("1", "pending", { branch: "topic", ...more })), {}, items);
  const item = {
    kind: "pr",
    url: URL,
    prState: "merged",
    checks: "passing",
    automatic: true,
  };

  const [matched] = draw({ prUrl: URL }, [item]);
  assert.deepStrictEqual(matched.pr, {
    label: "example-owner/example-repo#42",
    href: URL,
    prState: "merged",
    checks: "passing",
    finished: true,
  });
  assert.strictEqual(matched.branch, null);

  const [plain] = draw({ prUrl: "http://example.test/pr/1" }, [item]);
  assert.deepStrictEqual(plain.pr, {
    label: "http://example.test/pr/1",
    href: "http://example.test/pr/1",
    prState: null,
    checks: null,
    finished: false,
  });

  assert.strictEqual(draw({ prUrl: "javascript:alert(1)" })[0].pr!.href, null);

  const [branched] = draw({ prUrl: null }, [item]);
  assert.strictEqual(branched.pr, null);
  assert.strictEqual(branched.branch, "topic");
});

test("the task an item names changes no row", () => {
  const value = plan(
    phase("1", "in_progress", { prUrl: URL, tasks: [task("13")] }),
  );
  const items = [
    { id: "a", kind: "pr", url: URL, prState: "open", checks: "passing" },
    { id: "b", kind: "todo", status: "done" },
  ];
  const naming = items.map((item) => ({ ...item, task: "13" }));
  const drawn = rows(value, {}, naming);
  assert.strictEqual(drawn[0].pr!.prState, "open");
  assert.deepStrictEqual(drawn, rows(value, {}, items));
});

test("a plan of one phase, and one that has not arrived or is empty", () => {
  const single = rows(plan(phase("1")), {}, []);
  assert.deepStrictEqual(keys(single), ["phase/1"]);
  assert.strictEqual(single[0].id, "1");
  assert.deepStrictEqual(rows(null, {}, []), [
    { key: "loading", kind: "loading", text: "Loading the plan" },
  ]);
  assert.deepStrictEqual(rows(plan(), {}, []), []);
});

test("a plan of 51 phases, none split", () => {
  const phases = Array.from({ length: 51 }, (_, index) =>
    phase(String(index + 1), index < 40 ? "completed" : "pending"),
  );
  const closed = rows(plan(...phases), {}, []);
  assert.strictEqual(closed.length, 12);
  assert.strictEqual(closed[0].key, "phase/41");
  assert.ok(
    closed.slice(0, 11).every((row) => row.tasks === null && !row.foldable),
  );
  assert.strictEqual(closed[11].label, "Completed phases");
  assert.strictEqual(closed[11].count, 40);
  assert.strictEqual(closed[11].open, false);

  const open = rows(plan(...phases), { completed: true }, []);
  assert.strictEqual(open.length, 52);
  assert.strictEqual(open[11].key, "completed");
  assert.strictEqual(open[12].key, "phase/40");
});

test("the first phase in progress is unfolded, its tasks right after it", () => {
  const split = (id: string) =>
    phase(id, "in_progress", {
      tasks: [
        task("1", "completed"),
        task("2", "pending", {
          type: "verification",
          outcome: "issues_found",
          decision: "approved",
        }),
      ],
    });
  const drawn = rows(plan(split("1"), split("2")), {}, []);
  assert.deepStrictEqual(keys(drawn), [
    "phase/1",
    "phase/1/task/1",
    "phase/1/task/2",
    "phase/2",
  ]);
  assert.strictEqual(drawn[1].type, null);
  assert.deepStrictEqual(drawn[2], {
    key: "phase/1/task/2",
    kind: "task",
    foldable: false,
    open: false,
    defaultOpen: false,
    mark: { kind: "other", sign: "•", text: "pending" },
    id: "2",
    title: "Title 2",
    type: "verification",
    model: "sonnet",
    outcome: "issues found",
    decision: "approved",
    started: null,
    finished: null,
    ran: null,
    description: null,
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
    {},
    [],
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

test("a phase that completes while it was unfolded", () => {
  const at = (status: string) =>
    plan(phase("1", status, { tasks: [task("1")] }), phase("2"));

  assert.ok(rows(at("in_progress"), {}, [])[0].open);
  assert.deepStrictEqual(keys(rows(at("completed"), {}, [])), [
    "phase/2",
    "completed",
  ]);

  const chosen = { "phase/1": true, completed: true };
  assert.deepStrictEqual(keys(rows(at("completed"), chosen, [])), [
    "phase/2",
    "completed",
    "phase/1",
    "phase/1/task/1",
  ]);
});
