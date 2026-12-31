import assert from "node:assert";
import { test } from "vitest";

import type { Phase, Plan, Task } from "../../src/rules/initiative-section.ts";
import { prItem, stepOf } from "../../src/rules/initiative-step.ts";
import type { Fact } from "../../src/rules/initiative-step.ts";

const PULL = "https://github.com/example-owner/example-repo/pull/42";
const START = "2026-01-01T10:00:00Z";
const END = "2026-01-01T11:20:00Z";

const plan = (...phases: Phase[]): Plan => ({
  slug: "slug",
  stamp: "1",
  phases,
});

const phaseSheet = (more: Partial<Phase>, items: unknown = []) =>
  stepOf(plan({ id: "1", ...more }), "phase/1", items)!;

const taskSheet = (more: Partial<Task>) =>
  stepOf(
    plan({ id: "1", tasks: [{ id: "2", ...more }] }),
    "phase/1/task/2",
    [],
  )!;

/* A fact as its name and what follows it. */
const said = (facts: Fact[]) =>
  facts.map((fact) => {
    if (fact.kind === "text") return [fact.name, fact.text];
    if (fact.kind === "time")
      return [fact.name, fact.at, ...(fact.after ? [fact.after] : [])];
    return [fact.name, fact.label];
  });

const link = (more: Partial<Phase>, items?: unknown) =>
  phaseSheet(more, items).facts;

test("the sheet of a phase says every fact there is, in one order", () => {
  const sheet = phaseSheet({
    title: "The Card Index",
    status: "completed",
    says: { text: "done", mark: "done" },
    waitsFor: ["4", "5", "6"],
    tasks: [{ id: "1", status: "completed" }, { id: "2" }],
    startedAt: START,
    completedAt: END,
    splitStartedAt: "2026-01-01T09:00:00Z",
    changed: "2026-01-01T11:00:00Z",
    prUrl: PULL,
    branch: "topic",
    problem: "TASKS.json is not valid.",
    problemSince: "2026-01-01T11:05:00Z",
    readAt: "2026-01-01T10:55:00Z",
    leftOut: { entries: 2, fields: 1 },
    description: "About the <b>phase</b>.",
  });
  assert.strictEqual(sheet.word, "Phase");
  assert.strictEqual(sheet.id, "1");
  assert.strictEqual(sheet.title, "The Card Index");
  assert.deepStrictEqual(sheet.mark, {
    kind: "done",
    text: "done",
    forUser: false,
  });
  assert.strictEqual(sheet.description, "About the <b>phase</b>.");
  assert.deepStrictEqual(said(sheet.facts), [
    ["Waits for", "Phases 4, 5 and 6"],
    ["Tasks", "1 of 2 tasks"],
    ["Started", START],
    ["Finished", END, "ran 1 h 20 min"],
    ["Split started", "2026-01-01T09:00:00Z"],
    ["Files last changed", "2026-01-01T11:00:00Z"],
    ["Pull request", "example-owner/example-repo#42"],
    ["First seen", "2026-01-01T11:05:00Z"],
    ["Shows the reading of", "2026-01-01T10:55:00Z"],
    ["Left out", "2 entries and 1 field could not be read"],
  ]);
});

test("the sheet of a task says every fact there is, in one order", () => {
  const sheet = taskSheet({
    title: "Scan",
    status: "completed",
    says: { text: "done", mark: "done" },
    type: "verification",
    model: "opus",
    outcome: "issues_found",
    decision: "approved",
    startedAt: START,
    completedAt: END,
    description: "About the task.",
  });
  assert.strictEqual(sheet.word, "Task");
  assert.strictEqual(sheet.id, "2");
  assert.strictEqual(sheet.title, "Scan");
  assert.strictEqual(sheet.description, "About the task.");
  assert.deepStrictEqual(said(sheet.facts), [
    ["Type", "verification"],
    ["Model", "opus"],
    ["Outcome", "issues found"],
    ["Decision", "approved"],
    ["Started", START],
    ["Finished", END, "ran 1 h 20 min"],
  ]);
});

test("the sheet of a task has its result whole, and none where the plan has no text for it", () => {
  const result = "Added the form.\n\nThe <b>old</b> one is gone.";
  assert.strictEqual(taskSheet({ result }).result, result);
  for (const none of [undefined, null, "", " \n", 7, ["text"]])
    assert.strictEqual(taskSheet({ result: none }).result, null);
  assert.strictEqual(phaseSheet({}).result, null);
});

test("a sheet knows the address of its step, and whether it is in progress", () => {
  const task = taskSheet({ status: "in_progress" });
  assert.deepStrictEqual(task.address, { phase: "1", task: "2" });
  assert.strictEqual(task.inProgress, true);
  const phase = phaseSheet({ status: "completed" });
  assert.deepStrictEqual(phase.address, { phase: "1", task: null });
  assert.strictEqual(phase.inProgress, false);
});

test("a task has changes to show from its begin on, a phase while in progress and when completed", () => {
  for (const status of ["in_progress", "completed", "blocked"])
    assert.strictEqual(taskSheet({ status }).showsChanges, true, status);
  for (const status of ["in_progress", "completed"])
    assert.strictEqual(phaseSheet({ status }).showsChanges, true, status);
  for (const status of ["pending", undefined]) {
    assert.strictEqual(taskSheet({ status }).showsChanges, false, status);
    assert.strictEqual(phaseSheet({ status }).showsChanges, false, status);
  }
});

test("a phase and a task of which nothing more is known have a state alone", () => {
  for (const sheet of [phaseSheet({}), taskSheet({})]) {
    assert.deepStrictEqual(sheet.facts, []);
    assert.strictEqual(sheet.title, "");
    assert.strictEqual(sheet.description, null);
    assert.strictEqual(sheet.mark.text, "no status");
  }
});

test("a sheet holds the whole sentence", () => {
  const text = "working: Documents · Run the page's unit tests · 6\u00a0min";
  const says = { text, mark: "running" };
  assert.strictEqual(phaseSheet({ says }).mark.text, text);
  assert.strictEqual(taskSheet({ says }).mark.text, text);
  const more = { ...says, short: "not split into tasks yet" };
  assert.strictEqual(phaseSheet({ says: more }).mark.text, text);
});

test("the sheet of a phase that waits for the user says the short words, which hold it whole", () => {
  const text = "waits for you: Install the scan…";
  const short = "waits for you: Install the scanner on the shelf";
  const textOf = (says: Phase["says"]) => phaseSheet({ says }).mark.text;
  assert.strictEqual(textOf({ text, mark: "waiting", short }), short);
  for (const none of [undefined, null, ""])
    assert.strictEqual(textOf({ text, mark: "waiting", short: none }), text);
  const other = { text: "waiting for Phase 4", mark: "waiting" };
  assert.strictEqual(textOf({ ...other, short: "after 4" }), other.text);
});

test("a finish is said of what is finished, with how long it ran where both times are known", () => {
  const finished = (more: Partial<Phase & Task>) =>
    [phaseSheet(more), taskSheet(more)].map(
      ({ facts }) => said(facts).find(([name]) => name === "Finished") ?? null,
    );
  const both = { startedAt: START, completedAt: END };
  const ran = ["Finished", END, "ran 1 h 20 min"];
  const alone = ["Finished", END];

  assert.deepStrictEqual(finished({ status: "completed", ...both }), [
    ran,
    ran,
  ]);
  assert.deepStrictEqual(finished({ status: "completed", completedAt: END }), [
    alone,
    alone,
  ]);
  assert.deepStrictEqual(
    finished({ status: "completed", startedAt: "soon", completedAt: END }),
    [alone, alone],
  );
  assert.deepStrictEqual(finished({ status: "in_progress", ...both }), [
    null,
    null,
  ]);
});

test("a completed phase that warns has not finished", () => {
  const sheet = phaseSheet({
    status: "completed",
    completedAt: END,
    says: { text: "CI failed", mark: "warn" },
  });
  assert.deepStrictEqual(sheet.facts, []);
});

test("a time that cannot be read is left out", () => {
  const sheet = phaseSheet({ startedAt: "soon", changed: "later" });
  assert.deepStrictEqual(sheet.facts, []);
});

test("the problem of a phase is a fact where no sentence says it", () => {
  const problem = "TASKS.json is not valid.";
  assert.deepStrictEqual(phaseSheet({ problem }).facts, [
    { kind: "text", name: "Problem", text: problem, tone: "warn" },
  ]);
  const says = { text: problem, mark: "warn" };
  assert.deepStrictEqual(phaseSheet({ problem, says }).facts, []);
});

test("a phase links its pull request, with the state and checks of the session's item", () => {
  const item = {
    kind: "pr",
    url: PULL,
    prState: "merged",
    checks: "passing",
    automatic: true,
  };
  assert.deepStrictEqual(link({ prUrl: PULL }, [item]), [
    {
      kind: "pr",
      name: "Pull request",
      label: "example-owner/example-repo#42",
      href: PULL,
      prState: "merged",
      checks: "passing",
      finished: true,
    },
  ]);
  const elsewhere = "http://example.test/pr/1";
  assert.deepStrictEqual(link({ prUrl: elsewhere }, [item]), [
    {
      kind: "pr",
      name: "Pull request",
      label: elsewhere,
      href: elsewhere,
      prState: null,
      checks: null,
      finished: false,
    },
  ]);
  const [unsafe] = link({ prUrl: "javascript:alert(1)" });
  assert.strictEqual(unsafe.kind === "pr" && unsafe.href, null);
});

test("without a pull request a phase says its branch and links its commit", () => {
  const sha = "0123456789abcdef0123456789abcdef01234567";
  const commitUrl = `https://github.com/example-owner/example-repo/commit/${sha}`;
  assert.deepStrictEqual(link({ branch: "topic", commitUrl }), [
    { kind: "text", name: "Branch", text: "topic", tone: null },
    {
      kind: "link",
      name: "Commit",
      label: "example-owner/example-repo@0123456",
      href: commitUrl,
    },
  ]);
  assert.deepStrictEqual(link({ commitUrl: "javascript:alert(1)" }), []);
  assert.deepStrictEqual(
    said(link({ prUrl: PULL, branch: "topic", commitUrl })),
    [["Pull request", "example-owner/example-repo#42"]],
  );
});

test("a pr item belongs to the phase with its address", () => {
  const linked: Phase = { id: "1", prUrl: PULL };
  const item = { id: "a", kind: "pr", url: PULL };
  assert.strictEqual(prItem(linked, [null, item]), item);
  const slashed = { ...item, url: `${PULL}/` };
  assert.strictEqual(prItem(linked, [slashed]), slashed);
  assert.strictEqual(prItem({ ...linked, prUrl: `${PULL}/` }, [item]), item);
  assert.strictEqual(prItem(linked, [{ ...item, kind: "todo" }]), null);
  assert.strictEqual(prItem(linked, [{ ...item, url: `${PULL}0` }]), null);
  assert.strictEqual(prItem(linked, undefined), null);
  assert.strictEqual(prItem({ id: "1" }, [item]), null);
  assert.strictEqual(
    prItem(linked, [{ ...item, status: "dropped" }, slashed]),
    slashed,
  );
});

/* The reference of the task `task` of the phase `phase`, or of the phase alone. */
const referenceOf = (phase: Phase, task?: Task, slug = "card-index") => {
  const value = {
    ...plan({ ...phase, tasks: task ? [task] : [] }),
    slug,
  };
  const key = `phase/${phase.id}` + (task ? `/task/${task.id}` : "");
  return stepOf(value, key, [])!.reference;
};

test("a task is named by its plan's initiative, its phase, its own id and its title", () => {
  assert.deepStrictEqual(
    referenceOf({ id: "47" }, { id: "13", title: "Labels On The Drawers" }),
    {
      short: "P47 T13",
      line: "Phase 47, Task 13: Labels On The Drawers (initiative card-index)",
      name: "Copy a reference to this task, to name it to its session",
    },
  );
});

test("a phase is named by its plan's initiative, its id and its title", () => {
  assert.deepStrictEqual(
    referenceOf({ id: "47", title: "Search in the Catalogue" }),
    {
      short: "P47",
      line: "Phase 47: Search in the Catalogue (initiative card-index)",
      name: "Copy a reference to this phase, to name it to its session",
    },
  );
});

test("a reference is one line, whatever the plan's texts hold", () => {
  const title = "  Sort\r\nthe \t  drawers\n";
  assert.strictEqual(
    referenceOf({ id: "4\n7 " }, { id: " 1\n3", title }, "card\nindex ").line,
    "Phase 4 7, Task 1 3: Sort the drawers (initiative card index)",
  );
  assert.strictEqual(
    referenceOf({ id: "47", title }).line,
    "Phase 47: Sort the drawers (initiative card-index)",
  );
});

test("a reference to a step without a title has no colon", () => {
  for (const title of [undefined, "", " \n\t "]) {
    assert.strictEqual(
      referenceOf({ id: "47" }, { id: "13", title }).line,
      "Phase 47, Task 13 (initiative card-index)",
    );
    assert.strictEqual(
      referenceOf({ id: "47", title }).line,
      "Phase 47 (initiative card-index)",
    );
  }
});

test("an id that does not begin with a digit stands without a letter in the short form", () => {
  const task = referenceOf({ id: "api" }, { id: "scan" });
  assert.strictEqual(task.short, "api scan");
  assert.strictEqual(task.line, "Phase api, Task scan (initiative card-index)");
  assert.strictEqual(
    referenceOf({ id: "47" }, { id: "scan" }).short,
    "P47 scan",
  );
  assert.strictEqual(referenceOf({ id: "api" }, { id: "2b" }).short, "api T2b");
});

test("a step that is not in the plan has no sheet", () => {
  const value = plan({ id: "1", tasks: [{ id: "2" }] });
  assert.ok(stepOf(value, "phase/1", []));
  assert.strictEqual(stepOf(value, "phase/2", []), null);
  assert.strictEqual(stepOf(value, "phase/1/task/3", []), null);
  assert.strictEqual(stepOf(plan(), "phase/1", []), null);
});
