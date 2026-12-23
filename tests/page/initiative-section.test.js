"use strict";

const test = require("node:test");
const assert = require("node:assert");
const path = require("node:path");

const section = require(
  path.join(__dirname, "..", "..", "initiative-section.js"),
);

const {
  SECTION,
  isSummary,
  isPlan,
  lineOf,
  groups,
  countTasks,
  taskCountText,
  phaseMark,
  taskMark,
  prItem,
  sectionOpen,
  readFolds,
  foldsText,
  chosenFolds,
  toggled,
  rows,
} = section;

const URL = "https://github.com/example-owner/example-repo/pull/42";

function task(id, status = "pending", more = {}) {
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

function phase(id, status = "pending", more = {}) {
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

function plan(...phases) {
  return { slug: "slug", stamp: "1", problem: null, phases };
}

function summary(more = {}) {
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

const keys = (list) => list.map((row) => row.key);
const words = (mark) => `${mark.kind}: ${mark.text}`;

test("a summary of a known shape is accepted, a newer one with more fields too", () => {
  assert.ok(isSummary(summary()));
  assert.ok(isSummary(summary({ current: null, currentCount: 0 })));
  assert.ok(isSummary(summary({ added: { later: true } })));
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
    summary({ counts: { completed: "40" } }),
    summary({ total: "52" }),
    summary({ current: "45" }),
    summary({ current: { id: 45 } }),
    summary({ problem: "gone" }),
  ]) {
    assert.ok(!isSummary(value), JSON.stringify(value));
  }
});

test("a plan's shape", () => {
  assert.ok(isPlan(plan()));
  assert.ok(isPlan(plan(phase("1", null, { tasks: [task("1")] }))));
  assert.ok(isPlan({ ...plan(), added: 1 }));
  for (const value of [
    null,
    "plan",
    {},
    { ...plan(), phases: null },
    plan(null),
    plan(phase(1)),
    plan(phase("1", "pending", { title: {} })),
    plan(phase("1", "pending", { blockedBy: [1] })),
    plan(phase("1", "pending", { tasks: {} })),
    plan(phase("1", "pending", { tasks: [{}] })),
  ]) {
    assert.ok(!isPlan(value), JSON.stringify(value));
  }
});

test("the line names the phases done and the phase in progress", () => {
  assert.deepStrictEqual(lineOf(summary()), {
    slug: "slug",
    phases: "40 of 52 phases",
    current: "Phase 45: The Initiative Section, 5 of 12 tasks",
    more: null,
    problem: null,
  });
});

test("the line with a single phase, not split, without a title", () => {
  const line = lineOf(
    summary({
      total: 1,
      counts: { in_progress: 1 },
      current: { id: "1", title: null, done: 0, total: 0, split: false },
    }),
  );
  assert.strictEqual(line.phases, "0 of 1 phase");
  assert.strictEqual(line.current, "Phase 1, not split yet");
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
  const problem = { reason: "It is gone.", since: "2026-01-01T10:00:00Z" };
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
  assert.deepStrictEqual(without.problem, problem);
  const held = lineOf(summary({ problem }));
  assert.strictEqual(held.phases, "40 of 52 phases");
  assert.deepStrictEqual(held.problem, problem);
});

test("reverted and dropped count in no total, and only completed is done", () => {
  const tasks = [
    "completed",
    "reverted",
    "dropped",
    "pending",
    "odd",
    null,
  ].map((status, index) => task(String(index), status));
  assert.deepStrictEqual(countTasks(tasks), {
    split: true,
    done: 1,
    total: 4,
  });
  assert.strictEqual(
    taskCountText(phase("1", "pending", { tasks })),
    "1 of 4 tasks",
  );
  assert.strictEqual(
    taskCountText(phase("1", "pending", { tasks: [task("1", "completed")] })),
    "1 of 1 task",
  );
  assert.strictEqual(taskCountText(phase("1")), "not split yet");
  assert.strictEqual(
    taskCountText(phase("1", "pending", { problem: "Too large." })),
    null,
  );
});

test("completed phases are grouped apart, in file order", () => {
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
    ["1", "3"],
  );
  assert.strictEqual(grouped.completedLabel, "2 completed phases");
  assert.strictEqual(
    groups(plan(phase("1", "completed"))).completedLabel,
    "1 completed phase",
  );
});

test("every status of a phase and of a task, and unknown ones", () => {
  const expected = [
    ["completed", "done: done"],
    ["in_progress", "running: in progress"],
    ["pending", "open: not started"],
    ["reverted", "other: reverted"],
    ["dropped", "other: dropped"],
    ["on_hold_again", "other: on hold again"],
    [null, "other: no status"],
  ];
  for (const [status, mark] of expected) {
    assert.strictEqual(words(phaseMark(phase("1", status), [])), mark);
    assert.strictEqual(words(taskMark(task("1", status), [])), mark);
  }
});

test("every mark has a sign of its own", () => {
  const phases = [
    phase("1", "completed"),
    phase("2", "in_progress"),
    phase("3", "pending", { blockedBy: ["2"] }),
    phase("4"),
    phase("5", "reverted"),
  ];
  const signs = phases.map((p) => phaseMark(p, phases).sign);
  assert.strictEqual(new Set(signs).size, 5);
  assert.ok(signs.every(Boolean));
});

test("waiting for blockers, with each gate", () => {
  const phases = [
    phase("38", "completed"),
    phase("39", "in_progress"),
    phase("43"),
  ];
  const mark = (blockedBy, upstreamGate) =>
    phaseMark(phase("45", "pending", { blockedBy, upstreamGate }), phases).text;
  assert.strictEqual(mark(["39", "43"], "none"), "waiting for Phase 39 and 43");
  assert.strictEqual(
    mark(["38", "39"], "merged"),
    "waiting for Phase 39 to be merged",
  );
  assert.strictEqual(
    mark(["39", "43", "99"], "deployed"),
    "waiting for Phase 39, 43 and 99 to be deployed",
  );
  assert.strictEqual(mark(["38"], "deployed"), "not started");
  assert.strictEqual(
    taskMark(task("4", "pending", { blockedBy: ["3"] }), [task("3")]).text,
    "waiting for Task 3",
  );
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
  const draw = (more, items = []) =>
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

  assert.strictEqual(draw({ prUrl: "javascript:alert(1)" })[0].pr.href, null);

  const [branched] = draw({ prUrl: null }, [item]);
  assert.strictEqual(branched.pr, null);
  assert.strictEqual(branched.branch, "topic");
});

test("a plan of one phase, and one that has not arrived or is empty", () => {
  assert.deepStrictEqual(keys(rows(plan(phase("1")), {}, [])), ["phase/1"]);
  assert.deepStrictEqual(rows(null, {}, []), [
    { key: "loading", kind: "loading", text: "Loading the plan" },
  ]);
  assert.strictEqual(rows(plan(), {}, [])[0].kind, "note");
  const failed = { ...plan(), problem: { reason: "Gone.", since: null } };
  assert.deepStrictEqual(rows(failed, {}, []), []);
});

test("a plan of 51 phases, none split", () => {
  const phases = Array.from({ length: 51 }, (_, index) =>
    phase(String(index + 1), index < 40 ? "completed" : "pending"),
  );
  const closed = rows(plan(...phases), {}, []);
  assert.strictEqual(closed.length, 12);
  assert.strictEqual(closed[0].key, "phase/41");
  assert.ok(
    closed
      .slice(0, 11)
      .every((row) => row.tasks === "not split yet" && !row.foldable),
  );
  assert.strictEqual(closed[11].label, "40 completed phases");
  assert.strictEqual(closed[11].open, false);

  const open = rows(plan(...phases), { completed: true }, []);
  assert.strictEqual(open.length, 52);
  assert.strictEqual(open[11].key, "completed");
  assert.strictEqual(open[12].key, "phase/1");
});

test("the first phase in progress is unfolded, its tasks right after it", () => {
  const split = (id) =>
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
    mark: { kind: "open", sign: "○", text: "not started" },
    id: "2",
    title: "Title 2",
    type: "verification",
    model: "sonnet",
    outcome: "issues found",
    decision: "approved",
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

test("folds are closed by default, and only what differs is remembered", () => {
  assert.strictEqual(sectionOpen({}), false);
  const opened = toggled([], "slug", SECTION, false);
  assert.strictEqual(sectionOpen(chosenFolds(opened, "slug")), true);
  assert.deepStrictEqual(chosenFolds(opened, "other"), {});
  assert.deepStrictEqual(toggled(opened, "slug", SECTION, false), []);

  const folded = toggled([], "slug", "phase/1", true);
  assert.deepStrictEqual(chosenFolds(folded, "slug"), { "phase/1": false });
  assert.deepStrictEqual(toggled(folded, "slug", "phase/1", true), []);
});

test("the 50 slugs used last are remembered", () => {
  let memory = [];
  for (let n = 1; n <= 50; n++) {
    memory = toggled(memory, `s${n}`, SECTION, false);
  }
  memory = toggled(memory, "s1", "completed", false);
  memory = toggled(memory, "s51", SECTION, false);
  assert.strictEqual(memory.length, 50);
  assert.deepStrictEqual(chosenFolds(memory, "s2"), {});
  assert.deepStrictEqual(chosenFolds(memory, "s1"), {
    section: true,
    completed: true,
  });
  assert.deepStrictEqual(readFolds(foldsText(memory)), memory);
});

test("a stored value of an unknown shape is as none", () => {
  for (const stored of [
    null,
    "",
    "{",
    '"text"',
    "{}",
    "[1]",
    '[["slug"]]',
    '[["slug",{"section":"yes"}]]',
    '[[1,{"section":true}]]',
  ]) {
    assert.deepStrictEqual(readFolds(stored), [], String(stored));
  }
});

test("a phase that completes while it was unfolded", () => {
  const at = (status) =>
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
