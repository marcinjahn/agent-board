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

/* Pause all with this many sessions at work, on a server with the session controls. `sent` holds the
   `force` of each request, and `redraws` the kind of each drawing asked for. */
async function loaded(atWork: number) {
  const page = { atWork, sent: [] as boolean[], redraws: [] as string[] };
  vi.stubGlobal("window", { setTimeout });
  vi.doMock("../../src/end-session.ts", () => ({ CONFIRM_MS }));
  vi.doMock("../../src/redraw.ts", () => ({
    redraw: () => void page.redraws.push("now"),
    requestRedraw: () => void page.redraws.push("when free"),
  }));
  vi.doMock("../../src/session-pausing.ts", () => ({
    sessionsAtWork: () => Array.from({ length: page.atWork }, () => ({})),
    pauseAll: async (force: boolean) => void page.sent.push(force),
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
      atWork: null,
      pausing: false,
      asking: false,
      report: null,
    });
  }
  page.board.phase.value = "loading";
  assert.strictEqual(page.readPauseAll(), null);
});

test("Pause all has the number of the sessions at work, its question and its report", async () => {
  const page = await loaded(4);
  assert.deepStrictEqual(page.readPauseAll(), {
    atWork: 4,
    pausing: false,
    asking: false,
    report: null,
  });
  page.askToPauseAll();
  page.store.pauseAllReport.value = ["1 asked to pause."];
  assert.deepStrictEqual(page.readPauseAll(), {
    atWork: 4,
    pausing: false,
    asking: true,
    report: ["1 asked to pause."],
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
  assert.deepStrictEqual(page.sent, [false, true]);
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
