import assert from "node:assert";
import { test } from "vitest";

import type { PhaseAgents, PhaseChanges } from "../../src/payloads.ts";
import {
  commitHeading,
  endsAtText,
  isPhaseAgents,
  phaseAgentsText,
} from "../../src/rules/phase-work.ts";
import sample from "../fixtures/payloads/phase-agents.ts";
import changes from "../fixtures/payloads/phase-changes.ts";

const counted = (counts: Partial<PhaseAgents>): PhaseAgents => ({
  ...sample,
  agentsOfTasks: 0,
  sum: 0,
  ...counts,
});

test("the agents of a phase are said by their kinds, after their sum", () => {
  assert.strictEqual(
    phaseAgentsText(
      counted({ coordinatingAgents: 1, agentsOfTasks: 8, sum: 9 }),
    ),
    "9: 1 coordinating agent, 8 agents of its tasks",
  );
  assert.strictEqual(
    phaseAgentsText(
      counted({
        coordinatingAgents: 2,
        agentsOfTasks: 1,
        helpers: 2,
        sum: 5,
      }),
    ),
    "5: 2 coordinating agents, 1 agent of its tasks, 2 helpers",
  );
  assert.strictEqual(
    phaseAgentsText(counted({ agentsOfTasks: 1, helpers: 1, sum: 2 })),
    "2: 1 agent of its tasks, 1 helper",
  );
});

test("agents of one kind need no sum, and none have no line", () => {
  assert.strictEqual(
    phaseAgentsText(counted({ agentsOfTasks: 3, sum: 3 })),
    "3 agents of its tasks",
  );
  assert.strictEqual(
    phaseAgentsText(counted({ coordinatingAgents: 1, sum: 1 })),
    "1 coordinating agent",
  );
  assert.strictEqual(phaseAgentsText(counted({})), "");
});

test("a count that may miss some says so in front", () => {
  assert.strictEqual(
    phaseAgentsText(
      counted({
        coordinatingAgents: 1,
        agentsOfTasks: 2,
        sum: 3,
        atLeast: ["openLaunch"],
      }),
    ),
    "at least 3: 1 coordinating agent, 2 agents of its tasks",
  );
});

test("an answer without its counts is not taken for the agents", () => {
  assert.ok(isPhaseAgents(sample));
  assert.ok(!isPhaseAgents({ ...sample, coordinatingAgents: undefined }));
  assert.ok(!isPhaseAgents(null));
});

const endingAt = (endsAt: string): PhaseChanges => ({
  ...changes.changes,
  endsAt,
});

test("only a running phase says how far its changes go", () => {
  const list = endingAt("Task 7: Documents");
  assert.strictEqual(endsAtText(list, true), "up to Task 7 · Documents");
  assert.strictEqual(endsAtText(list, false), "");
  assert.strictEqual(
    endsAtText(endingAt("Add settings"), true),
    "up to Add settings",
  );
  assert.strictEqual(endsAtText(endingAt(""), true), "");
});

test("a commit is headed by its task, and without one by its subject", () => {
  assert.strictEqual(
    commitHeading({ task: "7", subject: "Task 7: Documents" }),
    "Task 7 · Documents",
  );
  assert.strictEqual(
    commitHeading({ task: "1", subject: "Add settings" }),
    "Task 1 · Add settings",
  );
  assert.strictEqual(
    commitHeading({ subject: "Task 7: Documents" }),
    "Task 7: Documents",
  );
});
