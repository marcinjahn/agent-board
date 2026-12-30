import assert from "node:assert";
import { afterEach, beforeEach, test, vi } from "vitest";

import type { DeployEntry } from "../../src/payloads.ts";

const MOCKED = [
  "../../src/board-reading.ts",
  "../../src/deploys-reading.ts",
  "../../src/page-history.ts",
  "../../src/page.tsx",
];

beforeEach(() => vi.resetModules());
afterEach(() => {
  vi.unstubAllGlobals();
  for (const module of MOCKED) vi.doUnmock(module);
});

const URL = "https://github.com/harbour/ferry-times/pull/12";
const TARGET = {
  url: URL,
  repo: "ferry-times",
  number: 12,
  title: "Show the winter timetable",
};
const FAILED: DeployEntry = {
  ...TARGET,
  id: "7",
  owner: "harbour",
  order: 1,
  state: "failed",
  requestedBy: "owner",
  requestedAt: "2026-03-04T10:00:00Z",
  note: { text: "after noon", at: "2026-03-04T10:00:00Z" },
  signals: [],
  runs: [],
  lines: [],
  section: "waiting",
  can: ["deploy_again"],
};

/* The form with an empty queue read, and a server that answers when the test says so. */
async function loaded() {
  const sent: { path: string; body: unknown }[] = [];
  let answer: (response: Response) => void = () => {};
  vi.stubGlobal("fetch", (path: string, options?: RequestInit) => {
    sent.push({ path, body: JSON.parse(options?.body as string) });
    return new Promise<Response>((resolve) => {
      answer = resolve;
    });
  });
  vi.stubGlobal("document", { activeElement: null });
  vi.doMock("../../src/board-reading.ts", () => ({ refresh: async () => {} }));
  vi.doMock("../../src/deploys-reading.ts", () => ({
    readDeploys: async () => {},
  }));
  vi.doMock("../../src/page-history.ts", () => ({ tellHistory: () => {} }));
  vi.doMock("../../src/page.tsx", () => ({ makeRoomForSheet: () => {} }));
  const form = await import("../../src/deploy-form.ts");
  const store = await import("../../src/stores/deploys.ts");
  const board = await import("../../src/stores/board.ts");
  board.phase.value = "ready";
  store.answer.value = {
    stamp: "1",
    hub: { state: "none", needing: 0, canStart: false },
    entries: [],
    offers: [],
  };
  return {
    form,
    store,
    board,
    sent,
    answer: (body: object, status = 200) =>
      answer(new Response(JSON.stringify(body), { status })),
  };
}

test("a request is sent once, and the queue shows it at once", async () => {
  const { form, store, sent, answer } = await loaded();
  form.askDeploy(TARGET);
  form.changeRequestNote("after noon");
  const first = form.sendDeploy();
  await form.sendDeploy();
  assert.strictEqual(sent.length, 1);
  assert.strictEqual(sent[0].path, "api/deploy-requests");
  assert.deepStrictEqual(sent[0].body, { url: URL, note: "after noon" });
  assert.deepStrictEqual(
    form.queueShown()?.requested.map(({ url, note }) => ({ url, note })),
    [{ url: URL, note: "after noon" }],
  );
  answer({ entry: null });
  await first;
  assert.strictEqual(store.asking.value, null);
  assert.deepStrictEqual(store.requestDrafts.value, {});
  assert.deepStrictEqual(form.queueShown()?.requested, []);
});

test("a blank note is not sent as one", async () => {
  const { form, sent, answer } = await loaded();
  form.askDeploy(TARGET);
  form.changeRequestNote(" \n");
  const request = form.sendDeploy();
  answer({ entry: null });
  await request;
  assert.deepStrictEqual(sent[0].body, { url: URL });
});

test("a note that is too long is not sent", async () => {
  const { form, store, sent } = await loaded();
  form.askDeploy(TARGET);
  form.changeRequestNote("a".repeat(501));
  await form.sendDeploy();
  assert.deepStrictEqual(sent, []);
  assert.deepStrictEqual(form.queueShown()?.requested, []);
  assert.strictEqual(store.asking.value?.target.url, URL);
});

for (const [name, leave, back] of [
  [
    "while the host is away",
    ({ board }) => (board.offline.value = true),
    ({ board }) => (board.offline.value = false),
  ],
  [
    "over the kept board",
    ({ board }) => (board.phase.value = "kept"),
    ({ board }) => (board.phase.value = "ready"),
  ],
] satisfies [
  string,
  (page: Awaited<ReturnType<typeof loaded>>) => unknown,
  (page: Awaited<ReturnType<typeof loaded>>) => unknown,
][])
  test(`a request ${name} is not sent, shown or refused, and keeps its text`, async () => {
    const page = await loaded();
    const { form, store, sent } = page;
    const queues: unknown[] = [];
    form.askDeploy(TARGET);
    form.changeRequestNote("after noon");
    leave(page);
    store.requests.subscribe((requests) => queues.push(requests));
    await form.sendDeploy();
    back(page);
    assert.deepStrictEqual(sent, []);
    assert.deepStrictEqual(queues, [{}]);
    assert.deepStrictEqual(store.refusals.value, {});
    assert.strictEqual(store.asking.value?.target.url, URL);
    assert.strictEqual(store.requestDrafts.value[URL], "after noon");
  });

test("a refusal takes the entry back and leaves the form with its text", async () => {
  const { form, store, answer } = await loaded();
  form.askDeploy(TARGET);
  form.changeRequestNote("after noon");
  const request = form.sendDeploy();
  answer({ error: "The pull request is closed." }, 409);
  await request;
  assert.deepStrictEqual(form.queueShown()?.requested, []);
  assert.strictEqual(store.asking.value?.target.url, URL);
  assert.strictEqual(store.requestDrafts.value[URL], "after noon");
  assert.strictEqual(store.refusals.value[URL], "The pull request is closed.");
});

test("a request that no hub can take yet is queued all the same", async () => {
  const { form, store, answer } = await loaded();
  form.askDeploy(TARGET);
  form.changeRequestNote("after noon");
  const request = form.sendDeploy();
  answer({ error: "no deploy hub runs and the board cannot start one" }, 503);
  await request;
  assert.strictEqual(store.asking.value, null);
  assert.deepStrictEqual(store.requestDrafts.value, {});
  assert.deepStrictEqual(store.refusals.value, {});
});

test("a server in between that is out of service has queued nothing", async () => {
  const { form, store, answer } = await loaded();
  form.askDeploy(TARGET);
  form.changeRequestNote("after noon");
  const request = form.sendDeploy();
  answer({}, 503);
  await request;
  assert.strictEqual(store.asking.value?.target.url, URL);
  assert.strictEqual(store.requestDrafts.value[URL], "after noon");
  assert.ok(store.refusals.value[URL]);
});

test("a refused request that was left keeps its text for the next time", async () => {
  const { form, store, answer } = await loaded();
  form.askDeploy(TARGET);
  form.changeRequestNote("after noon");
  const request = form.sendDeploy();
  form.closeDeployForm();
  answer({ error: "The pull request is closed." }, 409);
  await request;
  assert.strictEqual(store.asking.value, null);
  form.askDeploy(TARGET);
  assert.strictEqual(store.requestDrafts.value[URL], "after noon");
  assert.strictEqual(store.refusals.value[URL], "The pull request is closed.");
});

test("deploying again starts with the note of the entry, and cancelling sends nothing", async () => {
  const { form, store, sent } = await loaded();
  form.deployAgain(FAILED);
  assert.strictEqual(store.requestDrafts.value[URL], "after noon");
  form.changeRequestNote("now");
  form.closeDeployForm();
  form.deployAgain(FAILED);
  assert.strictEqual(store.requestDrafts.value[URL], "after noon");
  assert.deepStrictEqual(sent, []);
});
