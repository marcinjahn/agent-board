/* The question of Pause all, and when it is sent. */

import assert from "node:assert";
import { afterEach, beforeEach, test, vi } from "vitest";

const MOCKED = [
  "../../src/end-session.ts",
  "../../src/redraw.ts",
  "../../src/session-pausing.ts",
];
const CONFIRM_MS = 5000;

beforeEach(() => {
  vi.resetModules();
  vi.useFakeTimers();
});
afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllGlobals();
  for (const module of MOCKED) vi.doUnmock(module);
});

const TARGET_KEY = "agent-board.pause-target";

/* Pause all with this many sessions at work, on a server with the session controls, in a browser that
   remembers `word` as what to pause. `tagged` holds how many of them have each session tag, `sent`
   the `force` and the target of each request, and `redraws` the kind of each drawing asked for. */
async function loaded(atWork: number, word?: string) {
  const page = {
    atWork,
    tagged: {} as Record<string, number>,
    sent: [] as [boolean, string | null][],
    redraws: [] as string[],
    remembered: new Map(word === undefined ? [] : [[TARGET_KEY, word]]),
  };
  const localStorage = {
    getItem: (key: string) => page.remembered.get(key) ?? null,
    setItem: (key: string, value: string) =>
      void page.remembered.set(key, value),
    removeItem: (key: string) => void page.remembered.delete(key),
  };
  vi.stubGlobal("window", { setTimeout, localStorage });
  vi.doMock("../../src/end-session.ts", () => ({ CONFIRM_MS }));
  vi.doMock("../../src/redraw.ts", () => ({
    redraw: () => void page.redraws.push("now"),
    requestRedraw: () => void page.redraws.push("when free"),
  }));
  vi.doMock("../../src/session-pausing.ts", () => ({
    sessionsAtWork: (target: string | null) =>
      Array.from(
        {
          length: target === null ? page.atWork : (page.tagged[target] ?? 0),
        },
        () => ({}),
      ),
    pauseAll: async (force: boolean, target: string | null) =>
      void page.sent.push([force, target]),
  }));
  const store = await import("../../src/stores/session-controls.ts");
  store.controls.value = {};
  const board = await import("../../src/stores/board.ts");
  board.phase.value = "ready";
  return Object.assign(page, {
    board,
    store,
    ...(await import("../../src/pause-all.ts")),
  });
}

test("a server without the session controls has no Pause all", async () => {
  const page = await loaded(2);
  page.store.controls.value = null;
  page.store.controlsAbsent.value = true;
  for (const phase of ["kept", "ready"] as const) {
    page.board.phase.value = phase;
    assert.strictEqual(page.readPauseAll(), null);
  }
});

test("until the server has said its session controls, Pause all stands without a number and asks nothing", async () => {
  const page = await loaded(2);
  page.store.controls.value = null;
  page.store.pauseAllConfirm.value = true;
  for (const phase of ["kept", "ready"] as const) {
    page.board.phase.value = phase;
    assert.deepStrictEqual(page.readPauseAll(), {
      target: null,
      atWork: null,
      pausing: false,
      asking: false,
      report: null,
      targets: null,
    });
  }
  page.board.phase.value = "loading";
  assert.strictEqual(page.readPauseAll(), null);
});

test("Pause all has the number of the sessions at work, its question and its report", async () => {
  const page = await loaded(4);
  assert.deepStrictEqual(page.readPauseAll(), {
    target: null,
    atWork: 4,
    pausing: false,
    asking: false,
    report: null,
    targets: null,
  });
  page.askToPauseAll();
  page.store.pauseAllReport.value = ["1 asked to pause."];
  assert.deepStrictEqual(page.readPauseAll(), {
    target: null,
    atWork: 4,
    pausing: false,
    asking: true,
    report: ["1 asked to pause."],
    targets: null,
  });
  page.dismissPauseAllReport();
  assert.strictEqual(page.readPauseAll()?.report, null);
  assert.deepStrictEqual(page.sent, []);
});

test("the question goes away by itself after its time, counted from the last press", async () => {
  const page = await loaded(1);
  page.askToPauseAll();
  vi.advanceTimersByTime(CONFIRM_MS - 1);
  page.takeBackPauseAll();
  assert.strictEqual(page.readPauseAll()?.asking, false);

  page.askToPauseAll();
  vi.advanceTimersByTime(CONFIRM_MS - 1);
  assert.strictEqual(page.readPauseAll()?.asking, true);
  vi.advanceTimersByTime(1);
  assert.strictEqual(page.readPauseAll()?.asking, false);
  assert.strictEqual(page.redraws.at(-1), "when free");
  assert.deepStrictEqual(page.sent, []);
});

test("an answer sends its kind of pause and ends the question", async () => {
  const page = await loaded(2);
  for (const force of [false, true]) {
    page.askToPauseAll();
    await page.confirmedPauseAll(force);
    assert.strictEqual(page.readPauseAll()?.asking, false);
  }
  assert.deepStrictEqual(page.sent, [
    [false, null],
    [true, null],
  ]);
  assert.strictEqual(vi.getTimerCount(), 0);
});

test("while the host is away nothing is asked, and an answer to an earlier question sends nothing", async () => {
  const page = await loaded(2);
  page.board.offline.value = true;
  page.askToPauseAll();
  assert.strictEqual(page.readPauseAll()?.asking, false);

  page.board.offline.value = false;
  page.askToPauseAll();
  page.board.offline.value = true;
  await page.confirmedPauseAll(true);
  assert.deepStrictEqual(page.sent, []);
});

test("nothing is asked when no session works any more or a pause is on its way", async () => {
  const page = await loaded(1);
  page.askToPauseAll();
  page.store.pausingAll.value = true;
  assert.strictEqual(page.readPauseAll()?.asking, false);
  assert.strictEqual(page.readPauseAll()?.pausing, true);
  page.store.pausingAll.value = false;
  page.atWork = 0;
  assert.strictEqual(page.readPauseAll()?.asking, false);
});

const WORDS = [null, "sky", "teal", "lime", "pink", "purple"];

test("the list has all sessions and every session tag with the number each would ask", async () => {
  const page = await loaded(4);
  page.tagged = { teal: 2, pink: 1 };
  page.openPauseTargets();
  assert.deepStrictEqual(
    page.readPauseAll()?.targets,
    WORDS.map((target, at) => ({ target, atWork: [4, 0, 2, 0, 1, 0][at] })),
  );

  page.store.controls.value = null;
  assert.deepStrictEqual(
    page.readPauseAll()?.targets,
    WORDS.map((target) => ({ target, atWork: null })),
  );
});

test("opening the list takes back the question, and it does not close by itself", async () => {
  const page = await loaded(2);
  page.askToPauseAll();
  page.openPauseTargets();
  assert.strictEqual(page.readPauseAll()?.asking, false);
  assert.strictEqual(vi.getTimerCount(), 0);
  vi.advanceTimersByTime(CONFIRM_MS * 10);
  assert.ok(page.readPauseAll()?.targets);

  page.closePauseTargets();
  assert.strictEqual(page.readPauseAll()?.targets, null);
  assert.deepStrictEqual(page.sent, []);
});

test("asking closes the list", async () => {
  const page = await loaded(2);
  page.openPauseTargets();
  page.askToPauseAll();
  assert.strictEqual(page.readPauseAll()?.targets, null);
  assert.strictEqual(page.readPauseAll()?.asking, true);
});

test("the list opens while the host is away and sends nothing", async () => {
  const page = await loaded(2);
  page.board.offline.value = true;
  page.openPauseTargets();
  assert.ok(page.readPauseAll()?.targets);
  page.choosePauseTarget("teal");
  assert.strictEqual(page.readPauseAll()?.target, "teal");
  assert.deepStrictEqual(page.sent, []);
});

test("a chosen session tag is counted, sent and remembered, all sessions as no entry", async () => {
  const page = await loaded(4);
  page.tagged = { teal: 2 };
  page.openPauseTargets();
  page.choosePauseTarget("teal");
  assert.deepStrictEqual(page.readPauseAll(), {
    target: "teal",
    atWork: 2,
    pausing: false,
    asking: false,
    report: null,
    targets: null,
  });
  assert.strictEqual(page.remembered.get(TARGET_KEY), "teal");
  page.askToPauseAll();
  await page.confirmedPauseAll(false);
  assert.deepStrictEqual(page.sent, [[false, "teal"]]);

  page.choosePauseTarget(null);
  assert.strictEqual(page.readPauseAll()?.atWork, 4);
  assert.strictEqual(page.remembered.has(TARGET_KEY), false);
});

test("a target with no session at work stays and asks nothing", async () => {
  const page = await loaded(4, "lime");
  page.askToPauseAll();
  assert.strictEqual(page.readPauseAll()?.target, "lime");
  assert.strictEqual(page.readPauseAll()?.atWork, 0);
  assert.strictEqual(page.readPauseAll()?.asking, false);
});

test.each([
  ["purple", "purple"],
  ["crimson", null],
  [undefined, null],
])("the remembered word %s means the target %s", async (word, target) => {
  const page = await loaded(1, word);
  assert.strictEqual(page.readPauseAll()?.target, target);
});
