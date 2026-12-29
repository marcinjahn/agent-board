import assert from "node:assert";
import { afterEach, beforeEach, test, vi } from "vitest";

import type { ChangedFile, TaskChanges } from "../../src/payloads.ts";
import sample from "../fixtures/payloads/task-changes.ts";
import timelineOff from "../fixtures/payloads/task-timeline-off.ts";
import timeline from "../fixtures/payloads/task-timeline.ts";
import { closed, loaded, opened } from "./opened-step-page.ts";

const ROUND_MS = 10_000;

beforeEach(() => {
  vi.resetModules();
  vi.useFakeTimers();
});

afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

const FOLDED = "Cargo.lock";
const SHOWN = "src/a.rs";
const BINARY = "logo.bin";

const read: ChangedFile = {
  path: FOLDED,
  change: "deleted",
  added: 0,
  removed: 1,
  diff: { state: "shown", text: "@@ -1 +0,0 @@\n-numbat\n" },
};

/* The sheet of a finished task, whose timeline is asked for only once. */
async function withTimeline(answer: unknown = timeline) {
  const page = await loaded();
  page.follow(opened(false));
  await page.last().answer(answer);
  const held = () => page.work.value!.changes;
  return { ...page, held };
}

async function withList() {
  const page = await withTimeline();
  page.changes.foldChanges();
  await page.last().answer(sample);
  return page;
}

test("changes are asked for when they are unfolded, once", async () => {
  const { asked, held, changes, last } = await withTimeline();
  assert.strictEqual(asked.length, 1);
  assert.strictEqual(held().request, "notAsked");

  changes.foldChanges();
  assert.strictEqual(asked.length, 2);
  assert.ok(
    last().url.endsWith("/initiative/phases/1%2Fx/tasks/2/changes"),
    last().url,
  );
  assert.strictEqual(held().request, "asked");
  await last().answer(sample);
  assert.strictEqual(held().request, "answered");
  assert.deepStrictEqual(held().list, sample.changes);

  changes.foldChanges();
  assert.strictEqual(held().isUnfolded, false);
  changes.foldChanges();
  assert.strictEqual(asked.length, 2);
});

test("nothing asks for them again by itself", async () => {
  const { asked, follow, last, changes } = await loaded();
  follow(opened(true));
  await last().answer(timeline);
  changes.foldChanges();
  await last().answer(sample);
  for (let round = 0; round < 3; round++) {
    await vi.advanceTimersByTimeAsync(ROUND_MS);
    await last().answer({ ...timeline, stamp: "round " + round });
  }
  const urls = asked.map(({ url }) => url);
  assert.strictEqual(urls.filter((url) => url.endsWith("/changes")).length, 1);
  assert.strictEqual(urls.length, 5);
});

test("nothing is asked for where the setting is off", async () => {
  const { asked, changes, held } = await withTimeline(timelineOff);
  changes.foldChanges();
  changes.readChanges();
  changes.pressFile(SHOWN);
  changes.readFile(FOLDED);
  assert.strictEqual(asked.length, 1);
  assert.strictEqual(held().request, "notAsked");
});

test("unfolded before the timeline is there, they wait for what it says", async () => {
  const { asked, follow, last, changes } = await loaded();
  follow(opened(false));
  changes.foldChanges();
  assert.strictEqual(asked.length, 1);
  await last().answer(timeline);
  assert.strictEqual(asked.length, 2);
  await last().answer(sample);

  follow(closed);
  follow(opened(false));
  changes.foldChanges();
  await last().answer(timelineOff);
  assert.strictEqual(asked.length, 3);
});

test("a timeline that did not come does not keep them away", async () => {
  const { asked, follow, last, changes } = await loaded();
  follow(opened(false));
  changes.foldChanges();
  await last().fail();
  assert.strictEqual(asked.length, 2);
  assert.ok(last().url.endsWith("/changes"), last().url);
  await last().answer(sample);
});

test("a file's own route is asked only for a diff on request, and once", async () => {
  const { asked, held, changes, last } = await withList();
  changes.pressFile(SHOWN);
  changes.pressFile(BINARY);
  changes.pressFile("not/listed");
  assert.strictEqual(asked.length, 2);
  assert.deepStrictEqual([...held().unfoldedFiles], [SHOWN]);

  changes.pressFile(FOLDED);
  assert.strictEqual(asked.length, 3);
  assert.ok(last().url.endsWith("/changes/file?path=Cargo.lock"), last().url);
  assert.deepStrictEqual(held().files.get(FOLDED), { state: "awaited" });
  await last().answer({ file: read });
  const told = { state: "told", answer: { file: read } };
  assert.deepStrictEqual(held().files.get(FOLDED), told);

  changes.pressFile(FOLDED);
  assert.ok(!held().unfoldedFiles.has(FOLDED));
  changes.pressFile(FOLDED);
  assert.strictEqual(asked.length, 3);
  assert.deepStrictEqual(held().files.get(FOLDED), told);
});

test("the path of a file is one value of the address", async () => {
  const path = "a b/ü&task=1#x.txt";
  const list: TaskChanges = {
    ...sample.changes,
    files: [{ path, change: "modified", diff: { state: "onRequest" } }],
  };
  const { changes, last } = await withTimeline();
  changes.foldChanges();
  await last().answer({ changes: list });
  changes.pressFile(path);
  const { searchParams } = new URL(last().url, "http://localhost");
  assert.deepStrictEqual([...searchParams], [["path", path]]);
  await last().answer({ unavailable: { kind: "busy" } });
});

test("a diff that did not come can be asked for again", async () => {
  const { asked, held, changes, last } = await withList();
  changes.pressFile(FOLDED);
  await last().fail();
  assert.deepStrictEqual(held().files.get(FOLDED), { state: "failed" });
  changes.readFile(FOLDED);
  assert.strictEqual(asked.length, 4);
  await last().answer({ file: read });
  assert.strictEqual(held().files.get(FOLDED)?.state, "told");
});

test("another reading keeps the unfolded files that are still listed", async () => {
  const { asked, held, changes, last } = await withList();
  changes.pressFile(FOLDED);
  await last().answer({ file: read });
  changes.pressFile(SHOWN);
  changes.pressFile("notes.txt");

  changes.readChanges();
  changes.readChanges();
  assert.strictEqual(asked.length, 4);
  assert.deepStrictEqual(held().list, sample.changes);
  const files = sample.changes.files.filter(({ path }) => path !== "notes.txt");
  await last().answer({ changes: { ...sample.changes, files } });
  assert.deepStrictEqual([...held().unfoldedFiles].sort(), [FOLDED, SHOWN]);

  assert.strictEqual(asked.length, 5);
  assert.ok(last().url.endsWith("/changes/file?path=Cargo.lock"), last().url);
  assert.strictEqual(held().files.get(FOLDED)?.state, "told");
  const newer = { ...read, removed: 2 };
  await last().answer({ file: newer });
  assert.deepStrictEqual(held().files.get(FOLDED), {
    state: "told",
    answer: { file: newer },
  });
});

test("a failed reading takes no list away, and can be tried again", async () => {
  const { asked, held, changes, last } = await withList();
  changes.readChanges();
  await last().fail();
  assert.strictEqual(held().request, "failed");
  assert.deepStrictEqual(held().list, sample.changes);

  changes.readChanges();
  await last().answer({ unavailable: { kind: "busy" } });
  assert.deepStrictEqual(held().unavailable, { kind: "busy" });
  assert.deepStrictEqual(held().list, sample.changes);

  changes.readChanges();
  await last().answer({ something: "else" });
  assert.strictEqual(held().request, "failed");

  changes.readChanges();
  await last().answer({ unavailable: { kind: "hasConflict" } });
  assert.strictEqual(held().list, null);
  assert.strictEqual(held().isUnfolded, true);

  changes.readChanges();
  await last().answer(sample);
  assert.strictEqual(held().unavailable, null);
  assert.deepStrictEqual(held().list, sample.changes);
  assert.strictEqual(asked.length, 7);
});

test("a server that does not know the question leaves no block", async () => {
  const { held, changes, last } = await withTimeline();
  changes.foldChanges();
  await last().answer({ error: "not found" }, 404);
  assert.strictEqual(held().request, "none");
});

test("the lines that count as known are those from when the list was asked for", async () => {
  const { work, follow, last, asked, changes } = await loaded();
  follow(opened(true));
  await last().answer(timeline);
  changes.foldChanges();
  const list = last();
  await vi.advanceTimersByTimeAsync(ROUND_MS);
  const lines = timeline.lines.slice(1);
  await last().answer({ ...timeline, stamp: "newer", lines });
  assert.strictEqual(asked.length, 3);
  await list.answer(sample);
  assert.deepStrictEqual(work.value?.changes.knownLines, timeline.lines);
});

test("a closed sheet drops what is on its way, and the next one starts folded", async () => {
  const { work, follow, changes, last } = await withList();
  changes.pressFile(FOLDED);
  const file = last();
  changes.readChanges();
  const list = last();
  follow(closed);
  assert.ok(file.signal.aborted);
  assert.ok(list.signal.aborted);
  await file.answer({ file: read });
  await list.answer(sample);
  assert.strictEqual(work.value, null);

  follow(opened(false, "3"));
  await last().answer(timeline);
  /* Read through a function: the type of the value is still narrowed to the null above. */
  const held = () => work.value?.changes;
  assert.strictEqual(held()?.isUnfolded, false);
  assert.strictEqual(held()?.list, null);
});
