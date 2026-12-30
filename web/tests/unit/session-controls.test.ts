import assert from "node:assert";
import { afterEach, beforeEach, test, vi } from "vitest";

const START = Date.parse("2026-01-01T10:00:00Z");

beforeEach(() => {
  vi.resetModules();
  vi.useFakeTimers({ now: START, toFake: ["Date"] });
});
afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllGlobals();
  vi.doUnmock("../../src/redraw.ts");
});

const settled = () => new Promise((resolve) => setTimeout(resolve));

const PAUSABLE = { a: { pausable: true } };
const NOT_PAUSABLE = { a: { pausable: false, why: "not_launched" } };

/* The module with a server that answers when the test says so. */
async function loaded() {
  const requests: {
    path: string;
    answer: (body: unknown, status?: number) => Promise<void>;
    fail: () => Promise<void>;
  }[] = [];
  vi.stubGlobal(
    "fetch",
    (path: string) =>
      new Promise((resolve, reject) => {
        requests.push({
          path,
          answer: async (body, status = 200) => {
            resolve(new Response(JSON.stringify(body), { status }));
            await settled();
          },
          fail: async () => {
            reject(new TypeError("no server"));
            await settled();
          },
        });
      }),
  );
  vi.stubGlobal("window", { addEventListener: () => {} });
  let draws = 0;
  vi.doMock("../../src/redraw.ts", () => ({
    requestRedraw: () => void draws++,
  }));
  const module = await import("../../src/session-controls.ts");
  const { controls, controlsAbsent } =
    await import("../../src/stores/session-controls.ts");
  const board = await import("../../src/stores/board.ts");
  board.shownBoard.value = "first board";
  return {
    ...module,
    board,
    requests,
    known: () => controls.value,
    absent: () => controlsAbsent.value,
    draws: () => draws,
    pass: (seconds: number) =>
      void vi.setSystemTime(Date.now() + seconds * 1000),
  };
}

test("they are asked for with the first board, when a board changed and when 10 s have passed", async () => {
  const page = await loaded();
  page.readSessionControls();
  assert.deepStrictEqual(
    page.requests.map(({ path }) => path),
    ["api/session-controls"],
  );
  await page.requests[0]?.answer({ sessions: PAUSABLE });
  assert.deepStrictEqual(page.known(), PAUSABLE);
  assert.strictEqual(page.draws(), 1);

  page.pass(9);
  page.readSessionControls();
  assert.strictEqual(page.requests.length, 1);

  page.board.shownBoard.value = "second board";
  page.readSessionControls();
  assert.strictEqual(page.requests.length, 2);
  await page.requests[1]?.answer({ sessions: PAUSABLE });
  assert.strictEqual(page.draws(), 1);

  page.pass(10);
  page.readSessionControls();
  assert.strictEqual(page.requests.length, 3);
});

test("they are never asked for twice at a time, and after a press once more when the answer is there", async () => {
  const page = await loaded();
  page.readSessionControls();
  page.board.shownBoard.value = "second board";
  page.readSessionControls();
  page.readSessionControlsAnew();
  page.readSessionControlsAnew();
  assert.strictEqual(page.requests.length, 1);

  await page.requests[0]?.answer({ sessions: PAUSABLE });
  assert.strictEqual(page.requests.length, 2);
  await page.requests[1]?.answer({ sessions: NOT_PAUSABLE });
  assert.deepStrictEqual(page.known(), NOT_PAUSABLE);
  assert.strictEqual(page.requests.length, 2);

  page.readSessionControlsAnew();
  assert.strictEqual(page.requests.length, 3);
});

test("a server that does not know them is asked again only after 60 s, also after a press", async () => {
  const page = await loaded();
  page.readSessionControls();
  await page.requests[0]?.answer({ sessions: PAUSABLE });
  page.readSessionControlsAnew();
  await page.requests[1]?.answer({ error: "not found" }, 404);
  assert.strictEqual(page.known(), null);

  page.pass(59);
  page.board.shownBoard.value = "second board";
  page.readSessionControls();
  page.readSessionControlsAnew();
  assert.strictEqual(page.requests.length, 2);

  page.pass(1);
  page.readSessionControls();
  assert.strictEqual(page.requests.length, 3);
  await page.requests[2]?.answer({ sessions: PAUSABLE });
  assert.deepStrictEqual(page.known(), PAUSABLE);
});

test("a server that knows none is told from one that has not said it yet, and that is drawn", async () => {
  const page = await loaded();
  assert.strictEqual(page.absent(), false);
  page.readSessionControls();
  await page.requests[0]?.answer({ error: "out of order" }, 500);
  assert.strictEqual(page.absent(), false);
  assert.strictEqual(page.draws(), 0);

  page.readSessionControlsAnew();
  await page.requests[1]?.answer({ error: "not found" }, 404);
  assert.strictEqual(page.known(), null);
  assert.strictEqual(page.absent(), true);
  assert.strictEqual(page.draws(), 1);

  page.pass(60);
  page.readSessionControls();
  await page.requests[2]?.answer({ sessions: {} });
  assert.strictEqual(page.absent(), false);
  assert.strictEqual(page.draws(), 2);
});

test("any other failure keeps what is known", async () => {
  const page = await loaded();
  page.readSessionControls();
  await page.requests[0]?.answer({ sessions: PAUSABLE });
  const failures = [
    () => page.requests.at(-1)?.fail(),
    () => page.requests.at(-1)?.answer({ error: "out of order" }, 500),
    () => page.requests.at(-1)?.answer({}),
  ];
  for (const fail of failures) {
    page.readSessionControlsAnew();
    await fail();
    assert.deepStrictEqual(page.known(), PAUSABLE);
  }
  assert.strictEqual(page.requests.length, 1 + failures.length);
});

test("a request without an answer is given up, and its late answer is not used", async () => {
  const page = await loaded();
  page.readSessionControls();
  page.pass(19);
  page.readSessionControls();
  assert.strictEqual(page.requests.length, 1);
  page.pass(1);
  page.readSessionControls();
  assert.strictEqual(page.requests.length, 2);

  await page.requests[1]?.answer({ sessions: PAUSABLE });
  await page.requests[0]?.answer({ sessions: NOT_PAUSABLE });
  assert.deepStrictEqual(page.known(), PAUSABLE);
});
