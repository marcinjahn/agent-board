import assert from "node:assert";
import { afterEach, beforeEach, test, vi } from "vitest";

import type { ListsSnapshot } from "../../src/overview-lists.ts";
import type { TaskTimeline } from "../../src/payloads.ts";
import timeline from "../fixtures/payloads/task-timeline.ts";

const ROUND_MS = 10_000;

beforeEach(() => {
  vi.resetModules();
  vi.useFakeTimers();
});

afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

type Asked = {
  url: string;
  signal: AbortSignal;
  answer: (body: unknown, status?: number) => Promise<void>;
  fail: () => Promise<void>;
};

/* The module in a page in sight, with a server that answers when the test says so. */
async function loaded() {
  const asked: Asked[] = [];
  const page = Object.assign(new EventTarget(), { hidden: false });
  vi.stubGlobal("document", page);
  vi.stubGlobal("fetch", (url: string, { signal }: { signal: AbortSignal }) => {
    const { promise, resolve, reject } = Promise.withResolvers<Response>();
    const settled = async () => {
      await vi.advanceTimersByTimeAsync(0);
    };
    asked.push({
      url,
      signal,
      answer: (body, status = 200) => {
        resolve(new Response(JSON.stringify(body), { status }));
        return settled();
      },
      fail: () => {
        reject(new TypeError("Failed to fetch"));
        return settled();
      },
    });
    return promise;
  });
  const { followOpenedStep, followSight } =
    await import("../../src/step-work.ts");
  const { work } = await import("../../src/stores/step-work.ts");
  followSight();
  return {
    asked,
    work,
    follow: followOpenedStep,
    show(hidden: boolean) {
      page.hidden = hidden;
      page.dispatchEvent(new Event("visibilitychange"));
    },
    last: () => asked[asked.length - 1]!,
  };
}

/* The lists with the sheet of a step open. Only what is read of them is there. */
const opened = (inProgress = true, task: string | null = "2") =>
  ({
    sid: "a b",
    opened: {
      kind: "step",
      step: { address: { phase: "1/x", task }, inProgress },
    },
  }) as unknown as ListsSnapshot;

const closed = { sid: "a b", opened: null } as unknown as ListsSnapshot;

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
  assert.deepStrictEqual(work.value, { timeline: { state: "awaited" } });
  await last().answer(timeline);
  assert.deepStrictEqual(work.value, {
    timeline: { state: "told", answer: timeline },
  });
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
  assert.deepStrictEqual(work.value, { timeline: { state: "awaited" } });
  await asked[1]!.answer(stamped("new"));
  assert.deepStrictEqual(work.value, {
    timeline: { state: "told", answer: stamped("new") },
  });
});

test("the sheet of a phase asks nothing", async () => {
  const { asked, work, follow } = await loaded();
  follow(opened(true, null));
  assert.strictEqual(asked.length, 0);
  assert.strictEqual(work.value, null);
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
  assert.deepStrictEqual(work.value, { timeline: { state: "failed" } });
  await vi.advanceTimersByTimeAsync(ROUND_MS);
  assert.strictEqual(asked.length, 2);
  await last().answer({ error: "busy" }, 503);
  assert.deepStrictEqual(work.value, { timeline: { state: "failed" } });
  await vi.advanceTimersByTimeAsync(ROUND_MS);
  await last().answer({ stamp: "no timeline" });
  assert.deepStrictEqual(work.value, { timeline: { state: "failed" } });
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
  assert.deepStrictEqual(work.value, { timeline: { state: "none" } });
});
