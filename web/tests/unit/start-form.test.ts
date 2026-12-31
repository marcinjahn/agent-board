import assert from "node:assert";
import { afterEach, beforeEach, test, vi } from "vitest";

beforeEach(() => vi.resetModules());
afterEach(() => {
  vi.unstubAllGlobals();
  vi.doUnmock("../../src/open-session.ts");
});

/* The module with a server that answers a request when the test says so, by its order. */
async function loaded() {
  const requests: {
    path: string;
    body: unknown;
    answer: (body: unknown, status?: number) => Promise<void>;
  }[] = [];
  vi.stubGlobal(
    "fetch",
    (path: string, options?: RequestInit) =>
      new Promise((resolve) => {
        requests.push({
          path,
          body: options?.body ? JSON.parse(String(options.body)) : null,
          answer: async (body, status = 200) => {
            resolve(new Response(JSON.stringify(body), { status }));
            await settled();
          },
        });
      }),
  );
  const started: unknown[] = [];
  vi.doMock("../../src/open-session.ts", () => ({
    openStartingSession: (session: unknown) => started.push(session),
  }));
  const board = await import("../../src/stores/board.ts");
  board.phase.value = "ready";
  return {
    board,
    form: await import("../../src/start-form.ts"),
    store: await import("../../src/stores/start-form.ts"),
    requests,
    started,
  };
}

const settled = () => new Promise((resolve) => setTimeout(resolve));

const REQUEST = { directory: "/work/made-up", location: "host" };

test("a form that opens asks what may be started", async () => {
  const { form, store, requests } = await loaded();
  form.openForm();
  assert.strictEqual(store.offer.value, null);
  await requests[0]?.answer({
    available: true,
    reason: null,
    startNotice: null,
    home: "/home/someone",
    recentDirectories: ["/work/made-up", 7],
    locations: ["cage", "host"],
    cageModes: ["auto", "plan"],
    defaultCageMode: "plan",
  });
  assert.strictEqual(requests[0]?.path, "api/start");
  assert.deepStrictEqual(store.offer.value, {
    available: true,
    reason: "",
    notice: "",
    home: "/home/someone",
    recentDirectories: ["/work/made-up"],
    locations: ["cage", "host"],
    cageModes: ["auto", "plan"],
    cageMode: "plan",
    windowChoice: null,
  });
});

test.each([true, false])(
  "a server that can start without a window says which way it takes: %s",
  async (openWindow) => {
    const { form, store, requests } = await loaded();
    form.openForm();
    await requests[0]?.answer({
      available: false,
      reason: "no desktop",
      openWindow,
      withoutWindow: { available: true, reason: null },
    });
    assert.partialDeepStrictEqual(store.offer.value, {
      windowChoice: {
        openByDefault: openWindow,
        withoutWindow: { available: true, reason: "" },
      },
    });
  },
);

test("a start sends what was asked about the window", async () => {
  const { form, requests } = await loaded();
  form.openForm();
  form.submitStart({ ...REQUEST, window: false });
  assert.deepStrictEqual(requests[1]?.body, { ...REQUEST, window: false });
});

test("the first cage mode is chosen where the usual one is not offered", async () => {
  const { form, store, requests } = await loaded();
  form.openForm();
  await requests[0]?.answer({
    cageModes: ["auto", "plan"],
    defaultCageMode: "bypass",
  });
  assert.partialDeepStrictEqual(store.offer.value, { cageMode: "auto" });
});

test("an answer for a form closed and opened again changes nothing", async () => {
  const { form, store, requests } = await loaded();
  form.openForm();
  form.closeForm();
  form.openForm();
  await requests[0]?.answer({ error: "too late" }, 500);
  assert.strictEqual(store.offer.value, null);
  await requests[1]?.answer({ available: true, home: "/second" });
  assert.partialDeepStrictEqual(store.offer.value, { home: "/second" });
});

test("a listing for a form closed and opened again changes nothing", async () => {
  const { form, store, requests } = await loaded();
  form.openForm();
  form.browseDirectories("/first");
  form.closeForm();
  form.openForm();
  form.browseDirectories("/second dir");
  await requests[1]?.answer({ path: "/first", parent: "/", directories: [] });
  assert.deepStrictEqual(
    [store.browser.value.loading, store.browser.value.listing],
    [true, null],
  );
  assert.strictEqual(requests[3]?.path, "api/directories?path=%2Fsecond%20dir");
  await requests[3]?.answer({
    path: "/second dir",
    parent: null,
    directories: ["a"],
  });
  assert.strictEqual(store.browser.value.listing?.path, "/second dir");
});

test("a directory that cannot be read leaves the last one listed", async () => {
  const { form, store, requests } = await loaded();
  form.browseDirectories("");
  await requests[0]?.answer({
    path: "/work",
    parent: "/",
    directories: ["locked"],
  });
  form.listDirectory("/work/locked");
  await requests[1]?.answer({ error: "Permission denied" }, 400);
  assert.strictEqual(requests[0]?.path, "api/directories");
  assert.strictEqual(store.browser.value.listing?.path, "/work");
  assert.strictEqual(store.browser.value.problem, "Permission denied");
});

test("a start goes on to the starting session and leaves the form locked", async () => {
  const { form, store, requests, started } = await loaded();
  form.openForm();
  const failed = form.submitStart(REQUEST);
  await requests[1]?.answer({ name: "made-up", warning: "Slow" });
  assert.strictEqual(await failed, false);
  assert.deepStrictEqual(requests[1]?.body, REQUEST);
  assert.deepStrictEqual(started, [
    { name: "made-up", asked: "/work/made-up", generation: 1 },
  ]);
  assert.strictEqual(store.course.value, "running");
});

test.each([
  [
    { error: "No such directory", output: "said" },
    400,
    "No such directory",
    "said",
  ],
  [{}, 502, "The board server could not start the session (HTTP 502)", ""],
])("a refused start says why: %o", async (body, status, failure, output) => {
  const { form, store, requests, started } = await loaded();
  form.openForm();
  const failed = form.submitStart(REQUEST);
  await requests[1]?.answer(body, status);
  assert.strictEqual(await failed, true);
  assert.deepStrictEqual(store.course.value, { failure, output });
  assert.deepStrictEqual(started, []);
});

test("a start is not sent while the host is away, and says why in the form", async () => {
  const { board, form, store, requests } = await loaded();
  form.openForm();
  board.offline.value = true;
  assert.strictEqual(await form.submitStart(REQUEST), true);
  assert.strictEqual(requests.length, 1);
  assert.deepStrictEqual(store.course.value, {
    failure: "The host is not reached.",
    output: "",
  });
});

test("a start of a form closed and opened again changes nothing", async () => {
  const { form, store, requests, started } = await loaded();
  form.openForm();
  const failed = form.submitStart(REQUEST);
  form.closeForm();
  form.openForm();
  await requests[1]?.answer({ name: "made-up" });
  assert.strictEqual(await failed, false);
  assert.deepStrictEqual(started, []);
  assert.strictEqual(store.course.value, null);
});
