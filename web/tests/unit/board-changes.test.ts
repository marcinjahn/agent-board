import assert from "node:assert";
import { afterEach, beforeEach, test, vi } from "vitest";

import { itemKey } from "../../src/rules/session-follow.ts";

const MOCKED = [
  "../../src/page.tsx",
  "../../src/needs-you.ts",
  "../../src/notices.ts",
  "../../src/open-session.ts",
  "../../src/place.ts",
  "../../src/redraw.ts",
  "../../src/terminal.ts",
  "../../src/view-details.ts",
];

beforeEach(() => vi.resetModules());
afterEach(() => {
  vi.unstubAllGlobals();
  for (const module of MOCKED) vi.doUnmock(module);
});

const settled = () => new Promise((resolve) => setTimeout(resolve));

type Request = {
  path: string;
  body: unknown;
  answer: (body: unknown, status?: number) => Promise<void>;
  fail: () => Promise<void>;
};

const SID = "a";
const ACTION = { id: "shelves", kind: "action", title: "Label the shelves" };
const DECISION = {
  id: "loans",
  kind: "decision",
  title: "How long is a loan?",
};

const boardOf = (...items: object[]) => ({
  sessions: [{ id: SID, live: true, updatedAt: "2026-01-01T00:00:00Z", items }],
});

/* The page with a board of these items drawn, and a server that answers when the test says so.
   `counts` holds each count that the title was given. */
async function loaded(...items: object[]) {
  const requests: Request[] = [];
  vi.stubGlobal(
    "fetch",
    (path: string, options?: RequestInit) =>
      new Promise((resolve, reject) => {
        requests.push({
          path,
          body:
            typeof options?.body === "string" ? JSON.parse(options.body) : null,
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
  const localStorage = {
    getItem: () => null,
    setItem: () => {},
    removeItem: () => {},
  };
  vi.stubGlobal("window", { localStorage, addEventListener: () => {} });
  vi.stubGlobal("location", { hash: "#" + SID });
  vi.stubGlobal("document", {
    visibilityState: "visible",
    activeElement: null,
  });
  vi.stubGlobal("history", {
    state: null,
    pushState: () => {},
    replaceState: () => {},
    go: () => {},
  });

  const board = await import("../../src/stores/board.ts");
  const counts: number[] = [];
  vi.doMock("../../src/page.tsx", () => ({
    setNote: (text: string) => void (board.note.value = text),
    drawRowValues: () => {},
    drawTogether: (gather: () => void) => gather(),
    closeOverlays: () => {},
  }));
  vi.doMock("../../src/open-session.ts", () => ({ leaveSession: () => {} }));
  vi.doMock("../../src/needs-you.ts", () => ({
    showNeedsYouCount: (count: number) => void counts.push(count),
  }));
  vi.doMock("../../src/notices.ts", () => ({
    notifyOfBoard: () => {},
    expectTap: () => {},
    landTap: () => {},
  }));
  vi.doMock("../../src/place.ts", () => ({
    keepPlace: (change: () => void) => change(),
  }));
  vi.doMock("../../src/redraw.ts", () => ({
    redraw: () => {},
    requestRedraw: () => {},
    redrawItem: () => {},
  }));
  vi.doMock("../../src/terminal.ts", () => ({ handOverTerminal: () => {} }));
  vi.doMock("../../src/view-details.ts", () => ({
    reviewDetails: () => {},
    askForDetails: () => {},
  }));

  const changes = await import("../../src/board-changes.ts");
  const reading = await import("../../src/board-reading.ts");
  const rows = await import("../../src/stores/rows.ts");
  const selection = await import("../../src/stores/selection.ts");

  /* The request made last, which is the one the page waits for. */
  const last = () => requests.at(-1)!;
  /* Reads the board again, as the next poll does. */
  async function poll(...read: object[]) {
    const reads = reading.refresh();
    await last().answer(boardOf(...read));
    await reads;
  }
  /* The item as the lists draw it. */
  const shown = (id: string) =>
    selection.items.value.find((item) => item.id === id);
  await poll(...items);
  return {
    ...changes,
    reading,
    rows,
    requests,
    counts,
    last,
    poll,
    posts: () => requests.filter(({ path }) => path.endsWith("/user")),
    note: () => board.note.value,
    shown,
    given: (id: string) =>
      shown(id)?.user as { done?: boolean; answer?: string } | undefined,
  };
}

test("a tick is drawn and counted before the server is asked, and stays until a board has it", async () => {
  const page = await loaded(ACTION, DECISION);
  assert.strictEqual(page.counts.at(-1), 2);

  page.save({ sid: SID, id: ACTION.id }, { done: true });
  assert.deepStrictEqual(
    page.posts().map(({ path, body }) => ({ path, body })),
    [
      {
        path: `api/sessions/${SID}/items/${ACTION.id}/user`,
        body: { done: true },
      },
    ],
  );
  assert.strictEqual(page.given(ACTION.id)?.done, true);
  assert.strictEqual(page.counts.at(-1), 1);

  await page.last().answer({});
  assert.match(page.last().path, /^api\/board/);
  assert.strictEqual(page.given(ACTION.id)?.done, true);

  /* The session took the tick back before this board was read. */
  await page.last().answer(boardOf(ACTION, DECISION));
  assert.strictEqual(page.shown(ACTION.id)?.user, undefined);
  assert.strictEqual(page.counts.at(-1), 2);
});

test("a board whose read was under way when the write was answered does not end a change", async () => {
  const page = await loaded(ACTION);
  const early = page.reading.refresh();
  const underWay = page.last();
  page.save({ sid: SID, id: ACTION.id }, { done: true });
  await page.last().answer({});
  const later = page.last();

  await underWay.answer(boardOf(ACTION));
  await early;
  assert.strictEqual(page.given(ACTION.id)?.done, true);
  assert.strictEqual(page.counts.at(-1), 0);

  const stored = {
    ...ACTION,
    user: { done: true, at: "2026-01-01T12:00:00Z" },
  };
  await later.answer(boardOf(stored));
  assert.deepStrictEqual(page.shown(ACTION.id), stored);
  assert.deepStrictEqual(page.rows.pending.value, {});
});

test("a change that was saved is never called unsaved when the board cannot be read after it", async () => {
  const page = await loaded(ACTION);
  page.save({ sid: SID, id: ACTION.id }, { done: true });
  await page.last().answer({});
  await page.last().fail();
  assert.strictEqual(page.note(), "");
  assert.strictEqual(page.given(ACTION.id)?.done, true);

  const stored = {
    ...ACTION,
    user: { done: true, at: "2026-01-01T12:00:00Z" },
  };
  await page.poll(stored);
  assert.deepStrictEqual(page.shown(ACTION.id), stored);
});

test("a change that was not saved is taken back with its number, and says why", async () => {
  const page = await loaded(ACTION);
  const answers: [(request: Request) => Promise<void>, string][] = [
    [(post) => post.fail(), "That change was not saved. Try again."],
    [
      (post) => post.answer({ error: "not this" }, 500),
      "That change was not saved. Try again.",
    ],
    [
      (post) => post.answer({ error: "It is being sent." }, 409),
      "It is being sent.",
    ],
    [
      (post) => post.answer({ error: "no such item" }, 404),
      "Not saved: this session or item is no longer on the board.",
    ],
  ];
  for (const [answer, sentence] of answers) {
    page.save({ sid: SID, id: ACTION.id }, { done: true });
    assert.strictEqual(page.counts.at(-1), 0);
    await answer(page.last());
    assert.deepStrictEqual(page.shown(ACTION.id), ACTION);
    assert.strictEqual(page.counts.at(-1), 1);
    assert.strictEqual(page.note(), sentence);
  }
});

test("a typed answer is kept until it is saved, and its form opens again when it is refused", async () => {
  const page = await loaded({
    ...DECISION,
    user: { answer: "Three weeks", at: "2026-01-01" },
  });
  const of = { sid: SID, id: DECISION.id };
  page.changeAnswer(of);
  const [key] = Object.keys(page.rows.editing.value);
  page.rows.drafts.value = { [key]: "Four weeks" };

  page.saveAnswer(of, "Four weeks");
  assert.strictEqual(page.given(DECISION.id)?.answer, "Four weeks");
  assert.deepStrictEqual(page.rows.editing.value, {});
  assert.deepStrictEqual(page.rows.drafts.value, { [key]: "Four weeks" });

  await page.last().fail();
  assert.strictEqual(page.given(DECISION.id)?.answer, "Three weeks");
  assert.deepStrictEqual(page.rows.editing.value, { [key]: true });
  assert.deepStrictEqual(page.rows.drafts.value, { [key]: "Four weeks" });

  page.saveAnswer(of, "Four weeks");
  await page.last().answer({});
  assert.deepStrictEqual(page.rows.editing.value, {});
  assert.deepStrictEqual(page.rows.drafts.value, {});
});

test("a second press on a row whose change is on its way writes nothing", async () => {
  const page = await loaded(ACTION);
  const of = { sid: SID, id: ACTION.id };
  page.save(of, { done: true });
  page.save(of, { done: false });
  assert.strictEqual(page.posts().length, 1);
  assert.strictEqual(page.given(ACTION.id)?.done, true);

  await page.last().answer({});
  await page.poll({
    ...ACTION,
    user: { done: true, at: "2026-01-01T12:00:00Z" },
  });
  page.save(of, { done: false });
  assert.strictEqual(page.posts().length, 2);
});

test("an item whose tick the session took back is noted as asked again until the user ticks it", async () => {
  const ticked = {
    ...ACTION,
    user: { done: true, at: "2026-01-01T12:00:00Z" },
  };
  const page = await loaded(ticked, DECISION);
  const noted = () => Object.keys(page.rows.askedAgain.value);
  assert.deepStrictEqual(noted(), []);

  await page.poll(ACTION, DECISION);
  assert.deepStrictEqual(noted(), [itemKey(SID, ACTION.id)]);

  await page.poll({ ...ACTION, title: "Label all the shelves" }, DECISION);
  assert.deepStrictEqual(noted(), [itemKey(SID, ACTION.id)]);

  await page.poll(ticked, DECISION);
  assert.deepStrictEqual(noted(), []);
});

test("a change of an item that the board no longer has is not sent, and says so", async () => {
  const page = await loaded(ACTION);
  await page.poll();
  page.save({ sid: SID, id: ACTION.id }, { done: true });
  assert.strictEqual(page.posts().length, 0);
  assert.strictEqual(
    page.note(),
    "Not saved: this item is no longer on the board.",
  );
});
