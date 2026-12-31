/* The drafts of the sessions, and what becomes of the messages sent through the server. */

import assert from "node:assert";
import { afterEach, beforeEach, test, vi } from "vitest";

const MOCKED = [
  "../../src/control-view.ts",
  "../../src/needs-you.ts",
  "../../src/notices.ts",
  "../../src/open-session.ts",
  "../../src/page.tsx",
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
const PATH = `api/sessions/${SID}/messages`;

function session(fields: object = {}, id = SID) {
  return { id, live: true, controllable: true, items: [], ...fields };
}

/* The page with a board of these sessions read, the first of them on screen, and a server that
   answers when the test says so. */
async function loaded(...sessions: object[]) {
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
  vi.stubGlobal("document", { visibilityState: "visible" });
  vi.stubGlobal("history", {
    state: null,
    pushState: () => {},
    replaceState: () => {},
    go: () => {},
  });
  vi.doMock("../../src/control-view.ts", () => ({
    inputsNow: () => ({}),
    drawHostAway: () => {},
  }));
  vi.doMock("../../src/needs-you.ts", () => ({ showNeedsYouCount: () => {} }));
  vi.doMock("../../src/notices.ts", () => ({
    notifyOfBoard: () => {},
    expectTap: () => {},
    landTap: () => {},
  }));
  vi.doMock("../../src/open-session.ts", () => ({ leaveSession: () => {} }));
  vi.doMock("../../src/page.tsx", () => ({
    setNote: () => {},
    closeSheets: () => {},
    closeOverlays: () => {},
    hideStartForm: () => {},
    makeRoomForSheet: () => {},
    drawControl: () => {},
    drawTimeLabels: () => {},
  }));
  vi.doMock("../../src/place.ts", () => ({
    keepPlace: (change: () => void) => change(),
  }));
  vi.doMock("../../src/redraw.ts", () => ({
    redraw: () => {},
    requestRedraw: () => {},
  }));
  vi.doMock("../../src/terminal.ts", () => ({ handOverTerminal: () => {} }));
  vi.doMock("../../src/view-details.ts", () => ({
    reviewDetails: () => {},
    askForDetails: () => {},
  }));

  const delivery = await import("../../src/message-delivery.ts");
  const kept = await import("../../src/sent-messages.ts");
  const { draftOf } = await import("../../src/stores/messages.ts");
  const { words } = await import("../../src/rules/sent-messages.ts");
  const reading = await import("../../src/board-reading.ts");
  const { selectNone } = await import("../../src/selected-session.ts");

  const last = () => requests.at(-1)!;
  /* Reads the board again, as the next poll does. */
  async function pollBoard(board: object) {
    const reads = reading.refresh();
    await last().answer(board);
    await reads;
  }
  const poll = (...read: object[]) => pollBoard({ sessions: read });
  await poll(...sessions);
  requests.length = 0;

  function write(text: string, sid = SID) {
    draftOf(sid).value = text;
    delivery.sendDraft(sid);
  }
  return {
    ...delivery,
    ...kept,
    draftOf,
    selectNone,
    refresh: reading.refresh,
    requests,
    last,
    poll,
    pollBoard,
    write,
    /* Sends `text`, which the server takes under `id`, and reads the board that follows. */
    async deliver(text: string, id: string, ...read: object[]) {
      write(text);
      await last().answer({ id });
      await last().answer({ sessions: read });
    },
    posts: () => requests.filter(({ body }) => body !== null),
    lines: (sid = SID) =>
      kept
        .sentTo(sid)
        .map((message) => [message.text, message.state, words(message).text]),
  };
}

const listing = (state: string, error?: string) =>
  session({ messages: [{ id: "m1", state, ...(error && { error }) }] });

test("each session has one draft of its own, which every reader shares", async () => {
  const { draftOf } = await loaded(session(), session({}, "b"));
  draftOf("a").value = "Add the loans";
  assert.strictEqual(draftOf("a"), draftOf("a"));
  assert.strictEqual(draftOf("a").value, "Add the loans");
  assert.strictEqual(draftOf("b").value, "");
});

test("a draft and the messages go on with a session under its new id", async () => {
  const page = await loaded(session(), session({}, "b"));
  page.write("First", "b");
  await page.last().answer({ error: "no pane" }, 409);
  await page.last().answer({ sessions: [session(), session({}, "b")] });
  page.draftOf("b").value = "Second";

  await page.pollBoard({
    sessions: [session(), session({}, "c")],
    moved: { b: "c" },
  });
  assert.strictEqual(page.draftOf("c").value, "Second");
  assert.strictEqual(page.draftOf("b").value, "");
  assert.deepStrictEqual(page.lines("b"), []);
  assert.deepStrictEqual(page.lines("c"), [
    ["First", "failed", "Could not deliver. no pane"],
  ]);
});

test("Send empties the draft at once and keeps the text until it is delivered", async () => {
  const page = await loaded(session());
  page.write("Add the loans\n");
  assert.strictEqual(page.draftOf(SID).value, "");
  assert.deepStrictEqual(
    page.posts().map(({ path, body }) => [path, body]),
    [[PATH, { text: "Add the loans\n" }]],
  );
  assert.deepStrictEqual(page.lines(), [
    ["Add the loans\n", "sending", "Sending."],
  ]);

  await page.last().answer({ id: "m1" });
  await page.last().answer({ sessions: [listing("sending")] });
  assert.strictEqual(page.lines()[0]?.[1], "sending");
  await page.poll(listing("delivered"));
  assert.deepStrictEqual(page.lines(), [
    ["Add the loans\n", "delivered", "Delivered."],
  ]);
});

test.each([
  ["failed", "the pane is gone", "Could not deliver. the pane is gone"],
  [
    "unconfirmed",
    "",
    "Sent, not confirmed. It may have gone to a subagent whose view is open in the terminal.",
  ],
])(
  "a message that ended as %s keeps its text and is not sent again by itself",
  async (state, error, said) => {
    const page = await loaded(session());
    await page.deliver("Add the loans", "m1", listing(state, error));
    page.forgetDelivered(SID);
    await page.poll(session());
    assert.deepStrictEqual(page.lines(), [["Add the loans", state, said]]);
    assert.strictEqual(page.posts().length, 1);
  },
);

test("a late confirmation ends a message that was not confirmed", async () => {
  const page = await loaded(session());
  await page.deliver("Add the loans", "m1", listing("unconfirmed"));
  await page.poll(listing("delivered"));
  assert.deepStrictEqual(page.lines(), [
    ["Add the loans", "delivered", "Delivered."],
  ]);
});

test.each([
  [
    "refused with a reason",
    (post: Request) => post.answer({ error: "it is not live" }, 409),
    "Could not deliver. it is not live",
  ],
  [
    "refused without one",
    (post: Request) => post.answer(null, 502),
    "Could not deliver. HTTP 502",
  ],
  [
    "not answered",
    (post: Request) => post.fail(),
    "Could not deliver. Could not reach the board.",
  ],
])("a request that was %s says so and keeps the text", async (_, end, said) => {
  const page = await loaded(session());
  page.write("Add the loans");
  await end(page.last());
  assert.deepStrictEqual(page.lines(), [["Add the loans", "failed", said]]);
  assert.strictEqual(page.posts().length, 1);
});

test("a message taken without an id is not known to have arrived", async () => {
  const page = await loaded(session());
  page.write("Add the loans");
  await page.last().answer({});
  assert.strictEqual(page.lines()[0]?.[2], "Not known whether it arrived.");
});

test("a message is lost only when a board read after its answer does not have it", async () => {
  const page = await loaded(session());
  page.write("Add the loans");
  const post = page.last();
  const reads = page.refresh();
  const older = page.last();
  await post.answer({ id: "m1" });
  const newer = page.last();
  assert.notStrictEqual(newer, older);

  await older.answer({ sessions: [session()] });
  await reads;
  assert.strictEqual(page.lines()[0]?.[1], "sending");

  /* The same board as before, so only its being newer can tell. */
  await newer.answer({ sessions: [session()] });
  assert.deepStrictEqual(page.lines(), [
    ["Add the loans", "unknown", "Not known whether it arrived."],
  ]);
  assert.strictEqual(page.posts().length, 1);
});

test("Send again sends the text once more in the line of the message", async () => {
  const page = await loaded(session());
  for (const text of ["First", "Second"]) {
    page.write(text);
    await page.last().fail();
  }
  const texts = () => page.lines().map(([text, state]) => [text, state]);
  assert.deepStrictEqual(texts(), [
    ["Second", "failed"],
    ["First", "failed"],
  ]);

  const { key } = page.sentTo(SID)[1]!;
  page.sendAgain(SID, key);
  page.sendAgain(SID, key);
  assert.deepStrictEqual(
    page.posts().map(({ body }) => body),
    [{ text: "First" }, { text: "Second" }, { text: "First" }],
  );
  assert.deepStrictEqual(texts(), [
    ["Second", "failed"],
    ["First", "sending"],
  ]);
  await page.last().answer({ id: "m1" });
  await page.last().answer({ sessions: [listing("delivered")] });
  assert.deepStrictEqual(texts(), [
    ["Second", "failed"],
    ["First", "delivered"],
  ]);
});

test("while the host is away nothing is sent, nor by itself once it is back", async () => {
  const page = await loaded(session());
  page.write("First");
  await page.last().answer({ error: "it is not live" }, 409);
  await page.last().answer({ sessions: [session()] });
  const [failed] = page.sentTo(SID);

  const { offline } = await import("../../src/stores/board.ts");
  offline.value = true;
  page.write("Second");
  page.sendAgain(SID, failed!.key);
  await page.poll(session());

  assert.strictEqual(page.posts().length, 1);
  assert.strictEqual(page.draftOf(SID).value, "Second");
  assert.deepStrictEqual(page.sentTo(SID), [failed]);

  page.sendAgain(SID, failed!.key);
  page.sendDraft(SID);
  assert.deepStrictEqual(
    page.posts().map(({ body }) => body),
    [{ text: "First" }, { text: "First" }, { text: "Second" }],
  );
});

test("Discard takes the one message away", async () => {
  const page = await loaded(session());
  for (const text of ["First", "Second"]) {
    page.write(text);
    await page.last().fail();
  }
  page.discardSent(SID, page.sentTo(SID)[0]!.key);
  assert.deepStrictEqual(
    page.lines().map(([text]) => text),
    ["First"],
  );
});

test("a delivered message goes when the user sends the next one or leaves the session", async () => {
  const page = await loaded(session());
  await page.deliver("First", "m1", listing("delivered"));
  page.write("Second");
  assert.deepStrictEqual(
    page.lines().map(([text]) => text),
    ["Second"],
  );
  await page.last().answer({ id: "m2" });
  await page.last().answer({
    sessions: [session({ messages: [{ id: "m2", state: "delivered" }] })],
  });
  assert.strictEqual(page.lines()[0]?.[1], "delivered");
  page.selectNone();
  assert.deepStrictEqual(page.lines(), []);
});

test.each(["/clear", "  /model", "!ls", "\n !ls"])(
  "%j is for the terminal: it is not sent and stays in the draft",
  async (text) => {
    const page = await loaded(session());
    page.write(text);
    assert.deepStrictEqual(page.requests, []);
    assert.strictEqual(page.draftOf(SID).value, text);
    assert.deepStrictEqual(page.lines(), []);
  },
);

test("a / or ! further on is sent, blank text is not", async () => {
  const page = await loaded(session());
  page.write(" \n");
  assert.deepStrictEqual(page.requests, []);
  page.write("Look at src/loans!");
  assert.strictEqual(page.posts().length, 1);
});
