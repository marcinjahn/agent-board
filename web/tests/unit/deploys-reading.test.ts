import assert from "node:assert";
import { afterEach, beforeEach, test, vi } from "vitest";

const MOCKED = ["../../src/place.ts", "../../src/opened-deploy.ts"];

beforeEach(() => vi.resetModules());
afterEach(() => {
  vi.unstubAllGlobals();
  for (const module of MOCKED) vi.doUnmock(module);
});

const QUEUE = {
  stamp: "1",
  hub: { state: "none", needing: 0, canStart: false },
  entries: [],
  offers: [],
};

const settled = () => new Promise((resolve) => setTimeout(resolve));

/* The deploys on screen of a page that has read a board, with a server that answers a read of the queue
   when the test says so. */
async function loaded() {
  const reads: {
    answer: (body: object, status?: number) => Promise<void>;
    fail: () => Promise<void>;
  }[] = [];
  vi.stubGlobal(
    "fetch",
    () =>
      new Promise((resolve, reject) => {
        reads.push({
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
  vi.doMock("../../src/place.ts", () => ({
    keepPlace: (change: () => void) => change(),
  }));
  const closeLostEntry = vi.fn();
  vi.doMock("../../src/opened-deploy.ts", () => ({ closeLostEntry }));
  const reading = await import("../../src/deploys-reading.ts");
  const store = await import("../../src/stores/deploys.ts");
  const board = await import("../../src/stores/board.ts");
  board.phase.value = "ready";
  store.chosen.value = true;
  return { reading, store, board, reads, closeLostEntry };
}

test("a read that fails with the host reached says so until one succeeds", async () => {
  const { reading, store, reads } = await loaded();
  reading.followDeploys();
  await reads[0]?.fail();
  assert.strictEqual(store.readFailed.value, "the board server did not answer");

  reading.followDeploys();
  assert.notStrictEqual(store.readFailed.value, "");
  await reads[1]?.answer(QUEUE);
  assert.strictEqual(store.readFailed.value, "");
  assert.deepStrictEqual(store.answer.value, QUEUE);
});

test("a failure from before the host went away is forgotten with it", async () => {
  const { reading, store, board, reads } = await loaded();
  reading.followDeploys();
  await reads[0]?.fail();
  board.offline.value = true;
  assert.strictEqual(store.readFailed.value, "");
  board.offline.value = false;
  assert.strictEqual(store.readFailed.value, "");
});

test("a read that fails while the host is away says nothing and lets no entry go", async () => {
  const { reading, store, board, reads, closeLostEntry } = await loaded();
  reading.followDeploys();
  board.offline.value = true;
  await reads[0]?.fail();
  board.offline.value = false;
  assert.strictEqual(store.readFailed.value, "");
  assert.strictEqual(closeLostEntry.mock.calls.length, 0);
});

test("a read that hangs from before the host went away holds up no later one", async () => {
  const { reading, store, board, reads } = await loaded();
  reading.followDeploys();
  board.offline.value = true;
  board.offline.value = false;
  reading.followDeploys();
  reading.followDeploys();
  assert.strictEqual(reads.length, 2);

  await reads[0]?.fail();
  assert.strictEqual(store.readFailed.value, "");
  await reads[1]?.answer(QUEUE);
  assert.deepStrictEqual(store.answer.value, QUEUE);
});
