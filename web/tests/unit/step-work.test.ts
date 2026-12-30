import assert from "node:assert";
import { afterEach, beforeEach, test, vi } from "vitest";

import type { TaskTimeline } from "../../src/payloads.ts";
import { NO_CHANGES } from "../../src/stores/step-work.ts";
import timeline from "../fixtures/payloads/task-timeline.ts";
import { closed, loaded, opened } from "./opened-step-page.ts";
import type { Asked } from "./opened-step-page.ts";

const ROUND_MS = 10_000;

beforeEach(() => {
  vi.resetModules();
  vi.useFakeTimers();
});

afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

const stamped = (stamp: string): TaskTimeline => ({ ...timeline, stamp });

test("the sheet of a task asks as it opens, and holds the answer", async () => {
  const { asked, work, follow, last } = await loaded();
  follow(opened());
  assert.strictEqual(asked.length, 1);
  assert.ok(
    last().url.endsWith("/initiative/phases/1%2Fx/tasks/2/timeline"),
    last().url,
  );
  assert.ok(last().url.includes("a%20b"), last().url);
  assert.deepStrictEqual(work.value?.timeline, { state: "awaited" });
  await last().answer(timeline);
  assert.deepStrictEqual(work.value, {
    timeline: { state: "told", answer: timeline },
    earlierPages: [],
    earlierWish: "none",
    agents: null,
    changes: NO_CHANGES,
  });
});

test("a step opened on the kept board is asked for only after the first read", async () => {
  const { asked, follow, last } = await loaded();
  const { phase } = await import("../../src/stores/board.ts");
  phase.value = "kept";
  follow(opened());
  await vi.advanceTimersByTimeAsync(ROUND_MS);
  assert.strictEqual(asked.length, 0);

  phase.value = "ready";
  follow(opened());
  assert.strictEqual(asked.length, 1);
  await last().answer(timeline);
});

test("a task in progress is asked for every ten seconds, and a redraw asks nothing", async () => {
  const { asked, follow, last } = await loaded();
  follow(opened());
  await last().answer(timeline);
  follow(opened());
  await vi.advanceTimersByTimeAsync(ROUND_MS - 1);
  assert.strictEqual(asked.length, 1);
  await vi.advanceTimersByTimeAsync(1);
  assert.strictEqual(asked.length, 2);
  await last().answer(timeline);
  await vi.advanceTimersByTimeAsync(ROUND_MS);
  assert.strictEqual(asked.length, 3);
  await last().answer(timeline);
});

test("a finished task is asked for once, and once more when the plan finishes it", async () => {
  const { asked, follow, last } = await loaded();
  follow(opened(false));
  await last().answer(timeline);
  await vi.advanceTimersByTimeAsync(3 * ROUND_MS);
  assert.strictEqual(asked.length, 1);

  follow(closed);
  follow(opened(true));
  await last().answer(timeline);
  follow(opened(false));
  assert.strictEqual(asked.length, 3);
  await last().answer(timeline);
  await vi.advanceTimersByTimeAsync(3 * ROUND_MS);
  assert.strictEqual(asked.length, 3);
});

test("a task finished while an answer is on its way is asked for once more after it", async () => {
  const { asked, follow, last } = await loaded();
  follow(opened(true));
  follow(opened(false));
  assert.strictEqual(asked.length, 1);
  await last().answer(timeline);
  assert.strictEqual(asked.length, 2);
  await last().answer(timeline);
  await vi.advanceTimersByTimeAsync(3 * ROUND_MS);
  assert.strictEqual(asked.length, 2);
});

test("a hidden page asks nothing, and asks at once when it is in sight again", async () => {
  const { asked, follow, show, last } = await loaded();
  follow(opened());
  await last().answer(timeline);
  show(true);
  await vi.advanceTimersByTimeAsync(5 * ROUND_MS);
  assert.strictEqual(asked.length, 1);
  show(false);
  assert.strictEqual(asked.length, 2);
  await last().answer(timeline);
  await vi.advanceTimersByTimeAsync(ROUND_MS);
  assert.strictEqual(asked.length, 3);
  await last().answer(timeline);
});

test("there are never two requests at a time", async () => {
  const { asked, follow, show, last } = await loaded();
  follow(opened());
  await vi.advanceTimersByTimeAsync(3 * ROUND_MS);
  show(true);
  show(false);
  follow(opened());
  assert.strictEqual(asked.length, 1);
  await last().answer(timeline);
  assert.strictEqual(asked.length, 2);
  await last().answer(timeline);
});

test("a closed sheet empties the store, drops its answer and asks no more", async () => {
  const { asked, work, follow, show, last } = await loaded();
  follow(opened());
  follow(closed);
  assert.strictEqual(work.value, null);
  assert.ok(last().signal.aborted);
  await last().answer(timeline);
  assert.strictEqual(work.value, null);
  await vi.advanceTimersByTimeAsync(3 * ROUND_MS);
  show(false);
  assert.strictEqual(asked.length, 1);

  follow(opened());
  await last().answer(timeline);
  follow(null);
  assert.strictEqual(work.value, null);
});

test("another task's sheet starts empty, and takes no answer of the one before", async () => {
  const { asked, work, follow } = await loaded();
  follow(opened(true, "2"));
  follow(opened(true, "3"));
  assert.strictEqual(asked.length, 2);
  await asked[0]!.answer(stamped("old"));
  assert.deepStrictEqual(work.value?.timeline, { state: "awaited" });
  await asked[1]!.answer(stamped("new"));
  assert.deepStrictEqual(work.value?.timeline, {
    state: "told",
    answer: stamped("new"),
  });
});

test("the sheet of a phase asks only for its agents as it opens", async () => {
  const { asked, work, follow, last } = await loaded();
  follow(opened(true, null));
  assert.strictEqual(asked.length, 1);
  assert.ok(last().url.endsWith("/initiative/phases/1%2Fx/agents"), last().url);
  assert.deepStrictEqual(work.value?.timeline, { state: "none" });
});

test("an answer with the stamp that is held changes nothing", async () => {
  const { work, follow, last } = await loaded();
  follow(opened());
  await last().answer(stamped("one"));
  const held = work.value;
  await vi.advanceTimersByTimeAsync(ROUND_MS);
  await last().answer(stamped("one"));
  assert.strictEqual(work.value, held);
  await vi.advanceTimersByTimeAsync(ROUND_MS);
  await last().answer(stamped("two"));
  assert.notStrictEqual(work.value, held);
});

test("a failure is said only before the first answer, and is tried again with the next round", async () => {
  const { asked, work, follow, last } = await loaded();
  follow(opened(false));
  await last().fail();
  assert.deepStrictEqual(work.value?.timeline, { state: "failed" });
  await vi.advanceTimersByTimeAsync(ROUND_MS);
  assert.strictEqual(asked.length, 2);
  await last().answer({ error: "busy" }, 503);
  assert.deepStrictEqual(work.value?.timeline, { state: "failed" });
  await vi.advanceTimersByTimeAsync(ROUND_MS);
  await last().answer({ stamp: "no timeline" });
  assert.deepStrictEqual(work.value?.timeline, { state: "failed" });
  await vi.advanceTimersByTimeAsync(ROUND_MS);
  await last().answer(timeline);
  const held = work.value;
  assert.strictEqual(held?.timeline.state, "told");
  await vi.advanceTimersByTimeAsync(3 * ROUND_MS);
  assert.strictEqual(asked.length, 4);

  follow(opened(true));
  await last().fail();
  assert.strictEqual(work.value, held);
});

test("a server that knows no such task leaves no block", async () => {
  const { work, follow, last } = await loaded();
  follow(opened());
  await last().answer({ error: "not found" }, 404);
  assert.deepStrictEqual(work.value?.timeline, { state: "none" });
});

/* An answer with one line, called by its cursor, or by its stamp where it is the newest. */
const paged = (text: string, earlier: string | null): TaskTimeline => ({
  ...timeline,
  stamp: text,
  lines: [{ ...timeline.lines[0]!, text }],
  earlier,
});

const cursorOf = ({ url }: Asked) =>
  new URL(url, "http://localhost").searchParams.get("before");

/* A task whose newest answer and two pages before it are held. */
async function withTwoPages() {
  const page = await loaded();
  page.follow(opened());
  await page.last().answer(paged("new", "c 3"));
  page.askEarlier();
  await page.last().answer(paged("page 3", "c 2"));
  page.askEarlier();
  await page.last().answer(paged("page 2", "c 1"));
  return page;
}

const heldTexts = (work: Awaited<ReturnType<typeof loaded>>["work"]) =>
  work.value?.earlierPages.map(({ lines }) => lines[0]!.text);

test("each wish for earlier lines asks for the page before the oldest one", async () => {
  const { asked, work } = await withTwoPages();
  assert.deepStrictEqual(asked.map(cursorOf), [null, "c 3", "c 2"]);
  assert.deepStrictEqual(heldTexts(work), ["page 3", "page 2"]);
  assert.strictEqual(work.value?.earlierWish, "none");
});

test("a wish is asked for once, after the request that is on its way", async () => {
  const { asked, work, follow, last, askEarlier } = await loaded();
  follow(opened());
  await last().answer(paged("new", "c 3"));
  await vi.advanceTimersByTimeAsync(ROUND_MS);
  askEarlier();
  askEarlier();
  assert.strictEqual(asked.length, 2);
  assert.strictEqual(work.value?.earlierWish, "asked");
  await last().answer(paged("new", "c 3"));
  assert.deepStrictEqual(asked.map(cursorOf), [null, null, "c 3"]);
  await last().answer(paged("page 3", null));
  assert.strictEqual(asked.length, 3);
  assert.deepStrictEqual(heldTexts(work), ["page 3"]);
});

test("pages stay while the place they end at does", async () => {
  const { asked, work, last } = await withTwoPages();
  const pages = work.value?.earlierPages;
  await vi.advanceTimersByTimeAsync(ROUND_MS);
  await last().answer(paged("newer", "c 3"));
  assert.strictEqual(asked.length, 4);
  assert.strictEqual(work.value?.earlierPages, pages);
});

test("as many pages are asked for again when that place moves, and all come in one change", async () => {
  const { asked, work, last } = await withTwoPages();
  const held = work.value;
  let changes = 0;
  const stop = work.subscribe(() => changes++);
  changes = 0;

  await vi.advanceTimersByTimeAsync(ROUND_MS);
  await last().answer(paged("newer", "c 3b"));
  assert.strictEqual(cursorOf(last()), "c 3b");
  await last().answer(paged("page 3b", "c 2b"));
  assert.strictEqual(cursorOf(last()), "c 2b");
  assert.strictEqual(work.value, held);
  await last().answer(paged("page 2b", "c 1b"));

  stop();
  assert.strictEqual(asked.length, 6);
  assert.strictEqual(changes, 1);
  assert.deepStrictEqual(work.value?.timeline, {
    state: "told",
    answer: paged("newer", "c 3b"),
  });
  assert.deepStrictEqual(heldTexts(work), ["page 3b", "page 2b"]);
});

const running = (page: TaskTimeline): TaskTimeline => ({
  ...page,
  lines: page.lines.map((line) => ({ ...line, marks: ["running"] })),
});

/* As `withTwoPages()`, with something that still runs on the nearer page or on both. */
async function withRunningPages(isOnBoth = false) {
  const page = await loaded();
  page.follow(opened());
  await page.last().answer(paged("new", "c 3"));
  page.askEarlier();
  await page.last().answer(running(paged("page 3", "c 2")));
  page.askEarlier();
  const further = paged("page 2", "c 1");
  await page.last().answer(isOnBoth ? running(further) : further);
  return page;
}

test("a held page with a running line is asked for again with each round, and no other page is", async () => {
  const { asked, work, last } = await withRunningPages();
  const held = work.value;
  await vi.advanceTimersByTimeAsync(ROUND_MS);
  await last().answer(paged("new", "c 3"));
  assert.strictEqual(cursorOf(last()), "c 3");
  await last().answer(running(paged("page 3", "c 2")));
  assert.strictEqual(asked.length, 5);
  assert.strictEqual(work.value, held, "it still runs, so nothing changes");

  await vi.advanceTimersByTimeAsync(ROUND_MS);
  await last().answer(paged("new", "c 3"));
  await last().answer(paged("page 3", "c 2"));
  assert.strictEqual(asked.length, 7);
  assert.deepStrictEqual(work.value?.earlierPages[0]!.lines[0]!.marks, []);
  assert.strictEqual(work.value?.earlierPages[1], held?.earlierPages[1]);

  await vi.advanceTimersByTimeAsync(ROUND_MS);
  await last().answer(paged("new", "c 3"));
  assert.strictEqual(asked.length, 8, "nothing runs any more");
});

test("each held page with a running line is asked for at its own place", async () => {
  const { asked, work, last } = await withRunningPages(true);
  await vi.advanceTimersByTimeAsync(ROUND_MS);
  await last().answer(paged("newer", "c 3"));
  await last().answer(running(paged("page 3", "c 2")));
  await last().answer(paged("page 2", "c 1"));
  assert.deepStrictEqual(asked.slice(3).map(cursorOf), [null, "c 3", "c 2"]);
  assert.deepStrictEqual(
    work.value?.earlierPages.map(({ lines }) => lines[0]!.marks),
    [["running"], []],
  );
});

test("the pages after one that begins elsewhere now are asked for from there", async () => {
  const { asked, work, last } = await withRunningPages();
  await vi.advanceTimersByTimeAsync(ROUND_MS);
  await last().answer(paged("new", "c 3"));
  await last().answer(paged("page 3", "c 2b"));
  await last().answer(paged("page 2b", "c 1"));
  assert.deepStrictEqual(asked.slice(3).map(cursorOf), [null, "c 3", "c 2b"]);
  assert.deepStrictEqual(heldTexts(work), ["page 3", "page 2b"]);
});

test("a page that does not come again leaves all as it was until the next round", async () => {
  const { work, last } = await withTwoPages();
  const held = work.value;
  await vi.advanceTimersByTimeAsync(ROUND_MS);
  await last().answer(paged("newer", "c 3b"));
  await last().fail();
  assert.strictEqual(work.value, held);

  await vi.advanceTimersByTimeAsync(ROUND_MS);
  assert.strictEqual(cursorOf(last()), null);
  await last().answer(paged("newer", null));
  assert.deepStrictEqual(heldTexts(work), []);
});

test("an earlier page that does not come is said, and can be asked for again", async () => {
  const { asked, work, follow, last, askEarlier } = await loaded();
  follow(opened(false));
  await last().answer(paged("new", "c 3"));
  askEarlier();
  await last().fail();
  assert.strictEqual(work.value?.earlierWish, "failed");
  assert.deepStrictEqual(heldTexts(work), []);
  askEarlier();
  assert.strictEqual(asked.length, 3);
  await last().answer(paged("page 3", null));
  assert.strictEqual(work.value?.earlierWish, "none");
  assert.deepStrictEqual(heldTexts(work), ["page 3"]);
});

test("a sheet closed while an earlier page is on its way takes nothing of it", async () => {
  const { asked, work, follow, last, askEarlier } = await loaded();
  follow(opened());
  await last().answer(paged("new", "c 3"));
  askEarlier();
  follow(closed);
  assert.ok(last().signal.aborted);
  await last().answer(paged("page 3", null));
  assert.strictEqual(work.value, null);
  assert.strictEqual(asked.length, 2);
});
