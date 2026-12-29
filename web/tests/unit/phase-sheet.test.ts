import assert from "node:assert";
import { afterEach, beforeEach, test, vi } from "vitest";

import type { ChangedFile, PhaseChanges } from "../../src/payloads.ts";
import { fileKey } from "../../src/rules/task-changes.ts";
import agents from "../fixtures/payloads/phase-agents.ts";
import unavailable from "../fixtures/payloads/phase-changes-unavailable.ts";
import sample from "../fixtures/payloads/phase-changes.ts";
import { closed, loaded, opened } from "./opened-step-page.ts";

const ROUND_MS = 10_000;
const PATH = "src/a.rs";

beforeEach(() => {
  vi.resetModules();
  vi.useFakeTimers();
});

afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

const read = (text: string): ChangedFile => ({
  path: PATH,
  change: "modified",
  added: 1,
  removed: 0,
  diff: { state: "shown", text },
});

const onRequest: ChangedFile = {
  ...read(""),
  diff: { state: "onRequest" },
};

const commit = (task: string) => ({
  ...sample.changes.tasks[0]!,
  task,
  files: [onRequest],
});

/* Two tasks that changed the same file. */
const twoTasks: PhaseChanges = {
  ...sample.changes,
  files: [onRequest],
  tasks: [commit("1"), commit("2")],
};

async function withSheet(inProgress = false) {
  const page = await loaded();
  page.follow(opened(inProgress, null));
  await page.last().answer(agents);
  const held = () => page.work.value!.changes;
  return { ...page, held };
}

async function withList(list: PhaseChanges = twoTasks) {
  const page = await withSheet();
  page.changes.foldChanges();
  await page.last().answer({ changes: list });
  return page;
}

test("the agents of a phase are asked for as its sheet opens", async () => {
  const { asked, work, follow, last } = await loaded();
  follow(opened(false, null));
  assert.strictEqual(asked.length, 1);
  assert.ok(last().url.endsWith("/initiative/phases/1%2Fx/agents"), last().url);
  assert.deepStrictEqual(work.value?.timeline, { state: "none" });
  await last().answer(agents);
  assert.deepStrictEqual(work.value?.agents, agents);
  await vi.advanceTimersByTimeAsync(3 * ROUND_MS);
  assert.strictEqual(asked.length, 1);
});

test("a phase in progress is asked again every ten seconds, while it is in sight", async () => {
  const { asked, work, follow, show, last } = await loaded();
  follow(opened(true, null));
  await last().answer(agents);
  await vi.advanceTimersByTimeAsync(ROUND_MS);
  assert.strictEqual(asked.length, 2);
  await last().fail();
  assert.deepStrictEqual(work.value?.agents, agents);

  show(true);
  await vi.advanceTimersByTimeAsync(3 * ROUND_MS);
  assert.strictEqual(asked.length, 2);
  show(false);
  assert.strictEqual(asked.length, 3);
  await last().answer({ ...agents, stamp: "stamp-2", sum: 4 });
  assert.strictEqual(work.value?.agents?.sum, 4);

  follow(closed);
  await vi.advanceTimersByTimeAsync(3 * ROUND_MS);
  assert.strictEqual(asked.length, 3);
});

test("a server that does not tell of agents leaves the sheet without them", async () => {
  const { work, follow, last } = await loaded();
  follow(opened(false, null));
  await last().answer(null, 404);
  assert.strictEqual(work.value?.agents, null);
});

test("the changes are asked for only once they are unfolded", async () => {
  const { asked, held, changes, last } = await withSheet();
  assert.strictEqual(asked.length, 1);
  assert.strictEqual(held().request, "notAsked");

  changes.foldChanges();
  assert.strictEqual(asked.length, 2);
  assert.ok(
    last().url.endsWith("/initiative/phases/1%2Fx/changes"),
    last().url,
  );
  await last().answer(sample);
  assert.deepStrictEqual(held().list, sample.changes);
});

test("what was read while a phase was in progress is offered to be read again once it is over", async () => {
  const { follow, changes, last, asked, held } = await withSheet(true);
  const { readingStatus } = await import("../../src/rules/task-changes.ts");
  const over = () =>
    readingStatus(held(), { isPhase: true, inProgress: false, lines: [] });
  changes.foldChanges();
  await last().answer({ changes: twoTasks });
  follow(opened(false, null));
  assert.deepStrictEqual(over(), {
    text: "Read while it was in progress",
    canReadAgain: true,
  });
  const lists = asked.filter(({ url }) => url.endsWith("/changes"));
  assert.strictEqual(lists.length, 1);

  follow(opened(true, null));
  changes.readChanges();
  await last().answer({ unavailable: { kind: "hasConflict" } });
  follow(opened(false, null));
  assert.strictEqual(over().canReadAgain, true);
});

test("the switch between the forms asks nothing, and lasts while the sheet is open", async () => {
  const { asked, held, changes, follow } = await withList();
  assert.strictEqual(held().isByTask, false);

  changes.showByTask(true);
  assert.strictEqual(held().isByTask, true);
  follow(opened(false, null));
  changes.foldChanges();
  changes.foldChanges();
  assert.strictEqual(held().isByTask, true);
  changes.showByTask(false);
  assert.strictEqual(asked.length, 2);

  changes.showByTask(true);
  follow(closed);
  follow(opened(false, null));
  assert.strictEqual(held().isByTask, false);
});

test("the same file of two tasks is asked for and kept apart, by task", async () => {
  const { asked, held, changes } = await withList();
  changes.pressFile(PATH, "1");
  changes.pressFile(PATH, "2");
  changes.pressFile(PATH);
  const urls = asked.slice(2).map(({ url }) => url.split("/changes/file")[1]);
  assert.deepStrictEqual(urls, [
    "?path=src%2Fa.rs&task=1",
    "?path=src%2Fa.rs&task=2",
    "?path=src%2Fa.rs",
  ]);

  await asked[2]!.answer({ file: read("of one") });
  await asked[3]!.answer({ file: read("of two") });
  await asked[4]!.answer({ file: read("of all") });
  const texts = ["1", "2", null].map((task) => {
    const told = held().files.get(fileKey(task, PATH));
    assert.ok(told?.state === "told" && "file" in told.answer);
    return told.answer.file.diff.text;
  });
  assert.deepStrictEqual(texts, ["of one", "of two", "of all"]);

  changes.pressFile(PATH, "1");
  assert.ok(!held().unfoldedFiles.has(fileKey("1", PATH)));
  assert.ok(held().unfoldedFiles.has(fileKey("2", PATH)));
});

test("reading the changes again reads the unfolded diffs of each task again", async () => {
  const { asked, held, changes, last } = await withList();
  changes.pressFile(PATH, "2");
  await last().answer({ file: read("before") });

  changes.readChanges();
  await last().answer({ changes: { ...twoTasks, endsAt: "Later" } });
  assert.ok(last().url.endsWith("&task=2"), last().url);
  assert.strictEqual(asked.length, 5);
  assert.ok(held().unfoldedFiles.has(fileKey("2", PATH)));
});

test("a phase whose changes are not to be had says why", async () => {
  const { held, changes, last } = await withSheet();
  changes.foldChanges();
  await last().answer(unavailable);
  assert.deepStrictEqual(held().unavailable, unavailable.unavailable);
  assert.strictEqual(held().list, null);
});
