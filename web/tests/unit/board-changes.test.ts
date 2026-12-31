import assert from "node:assert";
import { afterEach, beforeEach, test, vi } from "vitest";

import { itemKey } from "../../src/rules/session-follow.ts";

const MOCKED = [
  "../../src/components/opened-row.tsx",
  "../../src/components/tracked-row.ts",
  "../../src/control-view.ts",
  "../../src/end-session.ts",
  "../../src/sheet-place.ts",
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
const OTHER = "b";
const ACTION = { id: "shelves", kind: "action", title: "Label the shelves" };
const DECISION = {
  id: "loans",
  kind: "decision",
  title: "How long is a loan?",
};

const boardOf = (...items: object[]) => ({
  sessions: [
    { id: SID, live: true, updatedAt: "2026-01-01T00:00:00Z", items },
    { id: OTHER, live: true, updatedAt: "2026-01-01T00:00:00Z", items: [] },
  ],
});

/* The board without items whose first session has this tag. */
function taggedBoard(tag?: string) {
  const [first, ...others] = boardOf().sessions;
  return { sessions: [{ ...first, tag }, ...others] };
}

/* The page with a board of these items drawn, and a server that answers when the test says so.
   `counts` holds each count that the title was given, `draws` what each draw of the lists shows, and
   `focused` what was given the focus, or brought into sight, as a row was opened or closed. */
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
  vi.stubGlobal("location", { hash: "#" + SID, pathname: "/" });
  vi.stubGlobal("document", {
    visibilityState: "visible",
    activeElement: null,
    getElementById: () => null,
    querySelector: () => null,
  });
  let entries = 0;
  vi.stubGlobal("history", {
    state: null,
    pushState: () => void entries++,
    replaceState: () => {},
    go: () => {},
  });

  const board = await import("../../src/stores/board.ts");
  const drawing = await import("../../src/stores/drawing.ts");
  const counts: number[] = [];
  const draws: { sheet: string | null; needsUser: string[] }[] = [];
  const focused: string[] = [];
  let readAnew = () => {};
  let rowsStanding = (): { key: string }[] => [];
  const noteDraw = () => {
    const lists = drawing.lists.value;
    const needs = lists?.parts.find(({ key }) => key === "needs");
    draws.push({
      sheet: lists?.opened?.key ?? null,
      needsUser:
        needs?.kind === "group" ? needs.rows.map(({ key }) => key) : [],
    });
  };
  vi.doMock("../../src/components/opened-row.tsx", () => ({
    focusOpenedRow: (part?: string) => void focused.push(`sheet ${part}`),
    isInOpenedRow: () => false,
    isInAnswerForm: () => false,
    showAnswerField: () => void focused.push("answer field in sight"),
  }));
  vi.doMock("../../src/components/tracked-row.ts", () => ({
    focusRow: (key: string) => focused.push(key) > 0,
  }));
  vi.doMock("../../src/control-view.ts", () => ({
    inputsNow: () => ({}),
    rescaleTerminalSoon: () => {},
  }));
  vi.doMock("../../src/end-session.ts", () => ({ confirmEnd: () => {} }));
  vi.doMock("../../src/sheet-place.ts", () => ({ placeSheet: () => {} }));
  vi.doMock("../../src/page.tsx", () => ({
    changeOverview: noteDraw,
    drawControl: () => {},
    focusBackButton: () => {},
    focusSessionList: () => {},
    setNote: (text: string) => void (board.note.value = text),
    drawRowValues: () => {},
    drawTogether: (gather: () => void) => gather(),
    closeOverlays: () => {},
    drawTimeLabels: () => {},
  }));
  vi.doMock("../../src/open-session.ts", () => ({ leaveSession: () => {} }));
  vi.doMock("../../src/needs-you.ts", () => ({
    showNeedsYouCount: (count: number) => void counts.push(count),
    hideNeedsYouCount: () => {},
  }));
  vi.doMock("../../src/notices.ts", () => ({
    notifyOfBoard: () => {},
    expectTap: () => {},
    landTap: () => {},
  }));
  vi.doMock("../../src/place.ts", () => ({
    keepPlace: (change: () => void) => change(),
    openRows: () => rowsStanding(),
  }));
  /* Of a redraw, only what it does to the lists and to the row that is open by itself. */
  vi.doMock("../../src/redraw.ts", () => ({
    redraw: () => readAnew(),
    requestRedraw: () => readAnew(),
    redrawItem: () => readAnew(),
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
  const { closeLostRow, openRow } = await import("../../src/opened-row.ts");
  const { outlineOf, readLists } = await import("../../src/overview-lists.ts");
  const { rowsOf } = await import("../../src/rules/list-outline.ts");
  const { currentSession, sessionOf, tagShown } =
    await import("../../src/sessions.ts");
  readAnew = () => {
    const session = currentSession();
    const lists = session ? readLists(session, drawing.lists.value) : null;
    drawing.lists.value = lists;
    const settle = closeLostRow(lists);
    noteDraw();
    settle();
  };
  rowsStanding = () =>
    drawing.lists.value ? rowsOf(outlineOf(drawing.lists.value)) : [];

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
    board,
    reading,
    rows,
    selection,
    requests,
    counts,
    draws,
    focused,
    last,
    poll,
    entries: () => entries,
    /** Opens the item by itself, as a press on its row does. */
    open: (id: string) =>
      openRow(
        { sid: SID, kind: "item", key: itemKey(SID, id) },
        { by: "press" },
      ),
    /** The row that is open by itself. */
    sheet: () => drawing.lists.value?.opened ?? null,
    go: (sid: string) => {
      selection.sid.value = sid;
      readAnew();
    },
    posts: () => requests.filter(({ path }) => path.endsWith("/user")),
    /** The writes of a tag, in the order they were sent. */
    tagPosts: () => requests.filter(({ path }) => path.endsWith("/tag")),
    tag: () => tagShown(sessionOf(SID)!),
    tagFailed: () => selection.tagFailed.value,
    note: () => board.note.value,
    shown,
    given: (id: string) =>
      shown(id)?.user as { done?: boolean; answer?: string } | undefined,
  };
}

/* The first import of the page's modules compiles all of them, which on a busy machine can outlast
   the time a test is given, so it is made before the tests. */
await loaded();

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

const LOANS = itemKey(SID, DECISION.id);
const SHELVES = itemKey(SID, ACTION.id);
const NOT_SAVED = "That change was not saved. Try again.";

/* An answer typed in the open row of the decision and sent, with no word of the server yet. */
async function answering() {
  const page = await loaded(DECISION, ACTION);
  page.open(DECISION.id);
  page.rows.drafts.value = { [LOANS]: "Four weeks" };
  page.focused.length = 0;
  const entries = page.entries();
  page.saveAnswer({ sid: SID, id: DECISION.id }, "Four weeks");
  return { ...page, newEntries: () => page.entries() - entries };
}

test.each([
  ["an answer", DECISION, { answer: "Four weeks" }],
  ["a decision closed without one", DECISION, { close: true }],
  ["a tick", ACTION, { done: true }],
] as const)(
  "%s closes the open row in the same draw that takes it from what needs the user",
  async (_name, item, patch) => {
    const page = await loaded(DECISION, ACTION);
    page.open(item.id);
    page.draws.length = 0;
    page.focused.length = 0;
    page.save({ sid: SID, id: item.id }, patch);
    const other = item === DECISION ? SHELVES : LOANS;
    assert.deepStrictEqual(page.draws, [{ sheet: null, needsUser: [other] }]);
    assert.deepStrictEqual(page.focused, [itemKey(SID, item.id)]);
  },
);

test("sending an answer again leaves its row open", async () => {
  const page = await loaded({
    ...DECISION,
    user: { answer: "Four weeks", at: "2026-01-01T12:00:00Z" },
  });
  page.open(DECISION.id);
  page.save({ sid: SID, id: DECISION.id }, { sendAgain: true });
  assert.strictEqual(page.posts().length, 1);
  assert.strictEqual(page.sheet()?.key, LOANS);
});

test("a refused answer opens its row again at the field, with the text, the reason and no new entry", async () => {
  const page = await answering();
  assert.strictEqual(page.sheet(), null);
  await page.last().fail();
  assert.strictEqual(page.sheet()?.key, LOANS);
  assert.deepStrictEqual(page.focused.slice(-2), [
    "sheet ans-" + DECISION.id,
    "answer field in sight",
  ]);
  assert.strictEqual(page.rows.drafts.value[LOANS], "Four weeks");
  assert.strictEqual(page.rows.unsaved.value[LOANS]?.text, NOT_SAVED);
  assert.strictEqual(page.note(), NOT_SAVED);
  assert.strictEqual(page.newEntries(), 0);
});

test("a refusal leaves another row that was opened meanwhile, and is told on its own", async () => {
  const page = await answering();
  page.open(ACTION.id);
  await page.last().fail();
  assert.strictEqual(page.sheet()?.key, SHELVES);
  assert.ok(!page.focused.includes("answer field in sight"));
  assert.strictEqual(page.rows.unsaved.value[LOANS]?.text, NOT_SAVED);
  assert.strictEqual(page.rows.drafts.value[LOANS], "Four weeks");
  assert.strictEqual(page.note(), NOT_SAVED);
});

test("a refusal opens nothing over another session, and is told in the row once that is back", async () => {
  const page = await answering();
  page.go(OTHER);
  await page.last().fail();
  assert.strictEqual(page.sheet(), null);
  assert.strictEqual(page.note(), NOT_SAVED);
  page.go(SID);
  assert.strictEqual(page.rows.unsaved.value[LOANS]?.text, NOT_SAVED);
  assert.strictEqual(page.rows.drafts.value[LOANS], "Four weeks");
});

test("a refused answer to an item that left the board stays open for its text to be copied", async () => {
  const page = await answering();
  const post = page.last();
  await page.poll(ACTION);
  await post.answer({ error: "no such item" }, 404);
  const sheet = page.sheet();
  assert.strictEqual(sheet?.kind === "item" && sheet.gone, true);
  assert.strictEqual(page.rows.drafts.value[LOANS], "Four weeks");
  assert.match(page.note(), /no longer on the board/);
});

test("a refused choice on an item that left the board opens nothing", async () => {
  const page = await loaded(DECISION, ACTION);
  page.open(DECISION.id);
  page.save({ sid: SID, id: DECISION.id }, { answer: "Three weeks" });
  const post = page.last();
  await page.poll(ACTION);
  await post.answer({ error: "no such item" }, 404);
  assert.strictEqual(page.sheet(), null);
  assert.match(page.note(), /no longer on the board/);
});

test("an open row whose item leaves the board closes, unless something is typed in it", async () => {
  const page = await loaded(DECISION, ACTION);
  page.open(DECISION.id);
  page.focused.length = 0;
  await page.poll(ACTION);
  assert.strictEqual(page.sheet(), null);
  assert.deepStrictEqual(page.focused, [SHELVES]);

  await page.poll(DECISION, ACTION);
  page.open(DECISION.id);
  page.rows.drafts.value = { [LOANS]: "Four weeks" };
  await page.poll(ACTION);
  const sheet = page.sheet();
  assert.strictEqual(sheet?.kind === "item" && sheet.gone, true);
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

test.each([
  ["while the host is away", "ready", true],
  ["on the kept board", "kept", false],
] as const)(
  "nothing is written and no change begins %s",
  async (_when, phase, offline) => {
    const page = await loaded(DECISION, ACTION);
    page.open(DECISION.id);
    page.rows.drafts.value = { [LOANS]: "Four weeks" };
    page.board.phase.value = phase;
    page.board.offline.value = offline;
    const requests = page.requests.length;

    page.saveAnswer({ sid: SID, id: DECISION.id }, "Four weeks");
    page.save({ sid: SID, id: ACTION.id }, { done: true });
    page.setTag(SID, "teal");
    page.dismissWindowNotice(SID);
    page.askToArchive(SID);
    await page.archive(SID);

    assert.strictEqual(page.requests.length, requests);
    assert.deepStrictEqual(page.rows.pending.value, {});
    assert.deepStrictEqual(page.rows.pendingTags.value, {});
    assert.deepStrictEqual(page.rows.noticesDismissed.value, {});
    assert.strictEqual(page.selection.confirmArchive.value, null);
    assert.strictEqual(page.sheet()?.key, LOANS);
    assert.deepStrictEqual(page.rows.drafts.value, { [LOANS]: "Four weeks" });
  },
);

test("what was refused while the host was away is not sent when it answers again", async () => {
  const page = await loaded(ACTION);
  page.board.offline.value = true;
  page.save({ sid: SID, id: ACTION.id }, { done: true });
  await page.poll(ACTION);
  assert.strictEqual(page.posts().length, 0);
  page.save({ sid: SID, id: ACTION.id }, { done: true });
  assert.strictEqual(page.posts().length, 1);
});

const TAG_PATH = `api/sessions/${SID}/tag`;
const NO_SESSION = { error: "no such session" };

/* The page once it has read a board whose first session has this tag. */
async function taggedPage(tag?: string) {
  const page = await loaded();
  const reads = page.reading.refresh();
  await page.last().answer(taggedBoard(tag));
  await reads;
  return {
    ...page,
    bodies: () => page.tagPosts().map(({ body }) => body),
  };
}

test("a tag is shown before the server is asked, and stays until a board has it", async () => {
  const page = await taggedPage();
  page.setTag(SID, "teal");
  assert.strictEqual(page.tag(), "teal");
  assert.deepStrictEqual(
    page.tagPosts().map(({ path, body }) => ({ path, body })),
    [{ path: TAG_PATH, body: { tag: "teal" } }],
  );

  await page.last().answer({});
  assert.match(page.last().path, /^api\/board/);
  assert.strictEqual(page.tag(), "teal");
  /* Another page changed it before this board was read. */
  await page.last().answer(taggedBoard("pink"));
  assert.strictEqual(page.tag(), "pink");
  assert.deepStrictEqual(page.rows.pendingTags.value, {});
});

test("a tag is removed with null, and the choice that is marked already sends nothing", async () => {
  const page = await taggedPage("teal");
  page.setTag(SID, "teal");
  assert.deepStrictEqual(page.bodies(), []);

  page.setTag(SID, null);
  assert.strictEqual(page.tag(), null);
  page.setTag(SID, null);
  assert.deepStrictEqual(page.bodies(), [{ tag: null }]);
});

test("a board whose read was under way when the tag was written does not take it back", async () => {
  const page = await taggedPage();
  const early = page.reading.refresh();
  const underWay = page.last();
  page.setTag(SID, "teal");
  await page.last().answer({});
  const later = page.last();

  await underWay.answer(taggedBoard());
  await early;
  assert.strictEqual(page.tag(), "teal");
  await later.answer(taggedBoard("teal"));
  assert.strictEqual(page.tag(), "teal");
  assert.deepStrictEqual(page.rows.pendingTags.value, {});
});

test("tags chosen while one is written wait for it, and only the last of them is sent", async () => {
  const page = await taggedPage();
  page.setTag(SID, "teal");
  const first = page.last();
  page.setTag(SID, "lime");
  page.setTag(SID, "pink");
  assert.strictEqual(page.tag(), "pink");
  assert.deepStrictEqual(page.bodies(), [{ tag: "teal" }]);

  await first.answer({});
  assert.strictEqual(page.tag(), "pink");
  assert.deepStrictEqual(page.bodies(), [{ tag: "teal" }, { tag: "pink" }]);
  await page.last().answer({});
  await page.last().answer(taggedBoard("pink"));
  assert.strictEqual(page.tag(), "pink");
  assert.strictEqual(page.tagPosts().length, 2);
});

test("going back to the tag of the board while another is written writes that one as well", async () => {
  const page = await taggedPage("sky");
  page.setTag(SID, "teal");
  const first = page.last();
  page.setTag(SID, "sky");
  await first.answer({});
  assert.deepStrictEqual(page.bodies(), [{ tag: "teal" }, { tag: "sky" }]);
  assert.strictEqual(page.tag(), "sky");
});

test("a tag that was not saved is taken back and called failed until the next choice", async () => {
  const page = await taggedPage("sky");
  const answers: ((post: Request) => Promise<void>)[] = [
    (post) => post.fail(),
    (post) => post.answer(NO_SESSION, 404),
    (post) => post.answer({ error: "out of order" }, 500),
  ];
  for (const answer of answers) {
    page.setTag(SID, "teal");
    assert.strictEqual(page.tagFailed(), null);
    await answer(page.last());
    assert.strictEqual(page.tag(), "sky");
    assert.strictEqual(page.tagFailed(), SID);
    assert.strictEqual(page.note(), "");
    await page.last().answer(taggedBoard("sky"));
  }
  page.setTag(SID, "sky");
  assert.strictEqual(page.tagFailed(), null);
  assert.strictEqual(page.tagPosts().length, answers.length);
});

test("a tag chosen while one that fails is written is sent, and the failure is not told", async () => {
  const page = await taggedPage();
  page.setTag(SID, "teal");
  const first = page.last();
  page.setTag(SID, "pink");
  await first.fail();
  assert.strictEqual(page.tag(), "pink");
  assert.strictEqual(page.tagFailed(), null);
  assert.deepStrictEqual(page.bodies(), [{ tag: "teal" }, { tag: "pink" }]);
});
