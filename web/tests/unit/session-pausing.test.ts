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
const ASKED = "2026-01-01T10:00:00.000Z";
const PAUSING = {
  state: "pausing",
  forced: false,
  words: "Pausing…",
  askedAt: ASKED,
};
const PAUSED = { ...PAUSING, state: "paused", words: "Paused" };
const DECISION = { id: "loans", kind: "decision", status: "open" };

function session(fields: object = {}, id = SID) {
  return { id, live: true, controllable: true, items: [], ...fields };
}

/* The page with a board of these sessions read, and a server that answers when the test says so.
   `counts` holds each count that the title was given. */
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
  vi.stubGlobal("location", { hash: "#" + SID, pathname: "/" });
  vi.stubGlobal("document", { visibilityState: "visible" });
  vi.stubGlobal("history", {
    state: null,
    pushState: () => {},
    replaceState: () => {},
    go: () => {},
  });
  const counts: number[] = [];
  vi.doMock("../../src/control-view.ts", () => ({
    inputsNow: () => ({}),
    rescaleTerminalSoon: () => {},
  }));
  vi.doMock("../../src/needs-you.ts", () => ({
    showNeedsYouCount: (count: number) => void counts.push(count),
    hideNeedsYouCount: () => {},
  }));
  vi.doMock("../../src/notices.ts", () => ({
    notifyOfBoard: () => {},
    expectTap: () => {},
    landTap: () => {},
  }));
  vi.doMock("../../src/open-session.ts", () => ({ leaveSession: () => {} }));
  vi.doMock("../../src/page.tsx", () => ({
    setNote: () => {},
    drawControl: () => {},
    closeSheets: () => {},
    closeOverlays: () => {},
    hideStartForm: () => {},
    makeRoomForSheet: () => {},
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

  const board = await import("../../src/stores/board.ts");
  const pausing = await import("../../src/session-pausing.ts");
  const reading = await import("../../src/board-reading.ts");
  const { silenceShown, sessionOf, needsYouCount } =
    await import("../../src/sessions.ts");
  const store = await import("../../src/stores/session-controls.ts");
  const rows = await import("../../src/stores/rows.ts");
  const selection = await import("../../src/stores/selection.ts");

  const last = () => requests.at(-1)!;
  /* Reads the board again, as the next poll does. */
  async function poll(...read: object[]) {
    const reads = reading.refresh();
    await last().answer({ sessions: read });
    await reads;
  }
  await poll(...sessions);
  requests.length = 0;
  counts.length = 0;
  return {
    ...pausing,
    board,
    store,
    rows,
    selection,
    requests,
    counts,
    last,
    poll,
    needsYouCount,
    silenced: () => silenceShown(sessionOf(SID)!),
    silenceFailed: (sid = SID) => store.silencesFailed.value[sid]?.words,
    outcome: () => store.pressOutcomes.value[SID],
    underWay: () => store.pressesUnderWay.value[SID],
    posts: () =>
      requests
        .filter(({ body }) => body !== null)
        .map(({ path, body }) => [path, body]),
  };
}

const PATH = `api/sessions/${SID}`;

test("a pause is on its way until the board that has it is read", async () => {
  const page = await loaded(session());
  void page.pauseSession(SID, true);
  assert.deepStrictEqual(page.posts(), [[PATH + "/pause", { force: true }]]);
  assert.strictEqual(page.underWay(), "pause");

  await page.last().answer({ pause: PAUSING });
  assert.match(page.last().path, /^api\/board/);
  assert.strictEqual(page.underWay(), "pause");

  await page.last().answer({ sessions: [session({ pause: PAUSING })] });
  assert.strictEqual(page.underWay(), undefined);
  assert.strictEqual(page.outcome()?.ok, true);
  assert.strictEqual(page.outcome()?.words, "");
  assert.strictEqual(page.last().path, "api/session-controls");
});

test("a press while another of the session is on its way is not sent, one of another session is", async () => {
  const page = await loaded(session(), session({}, "b"));
  void page.pauseSession(SID, false);
  void page.pauseSession(SID, true);
  void page.resumeSession(SID);
  void page.startAgain(SID);
  assert.strictEqual(page.requests.length, 1);
  void page.pauseSession("b", false);
  assert.deepStrictEqual(page.posts(), [
    [PATH + "/pause", { force: false }],
    ["api/sessions/b/pause", { force: false }],
  ]);
});

test("a press for a session that the board does not have is not sent", async () => {
  const page = await loaded(session());
  await page.pauseSession("gone", false);
  page.setSilenced("gone", true);
  assert.deepStrictEqual(page.requests, []);
});

test("a live session is resumed, one that is not is started where it ran", async () => {
  const live = await loaded(session({ pause: PAUSED }));
  void live.resumeSession(SID);
  assert.deepStrictEqual(live.posts(), [[PATH + "/resume", {}]]);

  vi.resetModules();
  const ended = await loaded(session({ live: false, pause: PAUSED }));
  void ended.resumeSession(SID);
  assert.deepStrictEqual(ended.posts(), [[PATH + "/resumed-start", {}]]);
  assert.strictEqual(ended.underWay(), "start");
});

test("a start sends the choice, keeps the warning and leaves the session shown", async () => {
  const ended = session({ live: false });
  const page = await loaded(ended);
  void page.startAgain(SID, { location: "cage", mode: "plan" });
  assert.deepStrictEqual(page.posts(), [
    [PATH + "/resumed-start", { location: "cage", mode: "plan" }],
  ]);
  await page.last().answer({ name: "shop", warning: "It has no workspace." });
  await page.last().answer({ sessions: [ended] });
  assert.deepStrictEqual(
    [page.outcome()?.press, page.outcome()?.ok, page.outcome()?.words],
    ["start", true, "It has no workspace."],
  );
  assert.strictEqual(page.selection.sid.value, SID);
});

test("a refused start names the directory that the controls have", async () => {
  const ended = session({ live: false });
  const page = await loaded(ended);
  page.store.controls.value = {
    [SID]: { pausable: false, directory: "/work/shop" },
  };
  void page.startAgain(SID);
  await page
    .last()
    .answer({ error: "its directory is gone", kind: "directory_gone" }, 409);
  await page.last().answer({ sessions: [ended] });
  assert.deepStrictEqual(
    [page.outcome()?.ok, page.outcome()?.kind, page.outcome()?.words],
    [false, "directory_gone", "Its directory is gone: /work/shop"],
  );
});

test("a failed press is told of until the next one, and also without an answer", async () => {
  const page = await loaded(session());
  void page.pauseSession(SID, false);
  await page.last().fail();
  await page.last().answer({ sessions: [session()] });
  assert.strictEqual(page.outcome()?.words, "That did not work. Try again.");

  await page.poll(session({ updatedAt: ASKED }));
  assert.ok(page.outcome());
  void page.pauseSession(SID, false);
  assert.strictEqual(page.outcome(), undefined);
});

test("a press whose board cannot be read is over all the same", async () => {
  const page = await loaded(session());
  void page.pauseSession(SID, false);
  await page.last().answer({ error: "no" }, 503);
  await page.last().fail();
  assert.strictEqual(page.underWay(), undefined);
  assert.strictEqual(
    page.outcome()?.words,
    "The session did not answer, so nothing was sent. Try again.",
  );
});

test("what became of a press is forgotten when the pause or the liveness changes", async () => {
  const changes = [
    session({ pause: PAUSING }),
    session({ live: false }),
    undefined,
  ];
  for (const changed of changes) {
    vi.resetModules();
    const page = await loaded(session());
    void page.pauseSession(SID, false);
    await page.last().fail();
    await page.last().answer({ sessions: [session()] });
    assert.ok(page.outcome());
    await page.poll(...(changed ? [changed] : []));
    assert.strictEqual(page.outcome(), undefined);
  }
});

const SILENCED = { silenced: { since: ASKED } };

test("a silence is shown and counted at once, and stays until a board has it", async () => {
  const page = await loaded(session({ items: [DECISION] }));
  assert.strictEqual(page.needsYouCount(), 1);
  page.setSilenced(SID, true);
  assert.strictEqual(page.silenced(), true);
  assert.deepStrictEqual(page.counts, [0]);
  assert.deepStrictEqual(page.posts(), [
    [PATH + "/silenced", { silenced: true }],
  ]);
  page.setSilenced(SID, true);
  assert.strictEqual(page.requests.length, 1);

  await page.last().answer({});
  assert.strictEqual(page.silenced(), true);
  await page
    .last()
    .answer({ sessions: [session({ items: [DECISION], ...SILENCED })] });
  assert.strictEqual(page.silenced(), true);
  assert.deepStrictEqual(page.rows.pendingSilences.value, {});
});

test("of two quick presses the later is written last and holds", async () => {
  const page = await loaded(session());
  page.setSilenced(SID, true);
  const first = page.last();
  page.setSilenced(SID, false);
  assert.strictEqual(page.silenced(), false);
  assert.strictEqual(page.posts().length, 1);

  await first.answer({});
  assert.deepStrictEqual(page.posts(), [
    [PATH + "/silenced", { silenced: true }],
    [PATH + "/silenced", { silenced: false }],
  ]);
  await page.last().answer({});
  await page.last().answer({ sessions: [session()] });
  assert.strictEqual(page.silenced(), false);
  assert.deepStrictEqual(page.rows.pendingSilences.value, {});
});

test("a silence that was not saved is taken back with a sentence, until the next press", async () => {
  const page = await loaded(session({ items: [DECISION] }));
  const failures: ((post: Request) => Promise<void>)[] = [
    (post) => post.fail(),
    (post) => post.answer({ error: "out of order" }, 500),
  ];
  for (const fail of failures) {
    page.setSilenced(SID, true);
    assert.deepStrictEqual(page.store.silencesFailed.value, {});
    await fail(page.last());
    assert.strictEqual(page.silenced(), false);
    assert.strictEqual(page.counts.at(-1), 1);
    assert.strictEqual(page.silenceFailed(), NOT_SAVED);
    await page.last().answer({ sessions: [session({ items: [DECISION] })] });
  }
});

const NOT_SAVED = "That change was not saved. Try again.";

type OnThePage = Awaited<ReturnType<typeof loaded>>;

/* The board that is read after the failure has these sessions. */
async function failToSilence(page: OnThePage, sid: string, read: object[]) {
  page.setSilenced(sid, true);
  await page.last().fail();
  await page.last().answer({ sessions: read });
  assert.strictEqual(page.silenceFailed(sid), NOT_SAVED);
}

test("a failed silence is forgotten when the pause, the liveness or the silence of its session changes", async () => {
  const other = session({}, "b");
  const changes = [
    session({ pause: PAUSING }),
    session({ live: false }),
    session(SILENCED),
    undefined,
  ];
  for (const changed of changes) {
    vi.resetModules();
    const page = await loaded(session(), other);
    await failToSilence(page, SID, [session(), other]);
    await failToSilence(page, "b", [session(), other]);
    await page.poll(session({ updatedAt: ASKED }), other);
    assert.strictEqual(page.silenceFailed(), NOT_SAVED);

    await page.poll(...(changed ? [changed] : []), other);
    assert.strictEqual(page.silenceFailed(), undefined);
    assert.strictEqual(page.silenceFailed("b"), NOT_SAVED);
  }
});

test("a change that the board brings with the failure of a silence does not take its words", async () => {
  const page = await loaded(session());
  await failToSilence(page, SID, [session({ pause: PAUSING })]);
  await page.poll(session({ pause: PAUSING }));
  assert.strictEqual(page.silenceFailed(), NOT_SAVED);
  await page.poll(session());
  assert.strictEqual(page.silenceFailed(), undefined);
});

test("a failed silence is forgotten with the next press that is made, not with a failed one", async () => {
  const both = [session(), session({}, "b")];
  const page = await loaded(...both);
  await failToSilence(page, SID, both);

  void page.pauseSession(SID, false);
  await page.last().fail();
  await page.last().answer({ sessions: both });
  assert.strictEqual(page.silenceFailed(), NOT_SAVED);

  void page.pauseSession("b", false);
  await page.last().answer({});
  await page.last().answer({ sessions: both });
  assert.strictEqual(page.silenceFailed(), NOT_SAVED);

  /* The board that is read has no trace of the pause yet, so the press alone takes the words. */
  void page.pauseSession(SID, false);
  await page.last().answer({});
  await page.last().answer({ sessions: both });
  assert.strictEqual(page.silenceFailed(), undefined);
});

test("Pause all would ask the live sessions at work that can be paused, silenced ones as well", async () => {
  const at = (state: string) => ({ derivedState: { state, since: ASKED } });
  const page = await loaded(
    session(at("working"), "working"),
    session(at("blocked"), "blocked"),
    session({ ...at("working"), ...SILENCED }, "silenced"),
    session(at("your_turn"), "idle"),
    session({}, "without a state"),
    session({ ...at("working"), pause: PAUSED }, "paused"),
    session({ ...at("working"), ending: { state: "ending" } }, "ending"),
    session({ ...at("working"), live: false }, "ended"),
    session(at("working"), "not pausable"),
    session(at("working"), "unknown"),
  );
  assert.deepStrictEqual(page.sessionsAtWork(null), []);
  const pausable = [
    "working",
    "blocked",
    "silenced",
    "idle",
    "without a state",
    "paused",
    "ending",
    "ended",
  ].map((id) => [id, { pausable: true }]);
  page.store.controls.value = {
    ...Object.fromEntries(pausable),
    "not pausable": { pausable: false, why: "not_launched" },
  };
  assert.deepStrictEqual(
    page.sessionsAtWork(null).map(({ id }) => id),
    ["working", "blocked", "silenced"],
  );
});

test("Pause all is sent once at a time and leaves its report", async () => {
  const page = await loaded(session());
  void page.pauseAll(true, null);
  void page.pauseAll(false, null);
  assert.deepStrictEqual(page.posts(), [["api/pauses", { force: true }]]);
  assert.strictEqual(page.store.pausingAll.value, true);
  await page.last().answer({
    asked: [{ sid: SID, title: "Shop" }],
    held: [],
    notReached: [],
    leftAlone: { idle: 0, alreadyPaused: 0, cannotBePaused: 0, starting: 0 },
  });
  await page.last().answer({ sessions: [session({ pause: PAUSING })] });
  assert.strictEqual(page.store.pausingAll.value, false);
  assert.deepStrictEqual(page.store.pauseAllReport.value, [
    "1 asked to pause.",
  ]);

  void page.pauseAll(false, null);
  assert.strictEqual(page.store.pauseAllReport.value, null);
  await page.requests.findLast(({ body }) => body !== null)?.fail();
  await page.last().answer({ sessions: [session()] });
  assert.deepStrictEqual(page.store.pauseAllReport.value, [
    "That did not work. Try again.",
  ]);
});

test("of a session tag only the sessions that show it are counted", async () => {
  const at = (tag?: string) => ({
    tag,
    derivedState: { state: "working", since: ASKED },
  });
  const page = await loaded(
    session(at("teal"), "teal"),
    session(at("pink"), "pink"),
    session(at("crimson"), "unknown word"),
    session(at(), "untagged"),
    session(at("teal"), "retagged"),
    session({ ...at("teal"), pause: PAUSED }, "paused"),
  );
  const ids = [
    "teal",
    "pink",
    "unknown word",
    "untagged",
    "retagged",
    "paused",
  ];
  page.store.controls.value = Object.fromEntries(
    ids.map((id) => [id, { pausable: true }]),
  );
  /* A tag that the user just set counts before a board has it. */
  page.rows.pendingTags.value = {
    retagged: { tag: "pink", answeredAt: null },
  };

  const counted = (tag: "teal" | "pink" | "lime" | null) =>
    page.sessionsAtWork(tag).map(({ id }) => id);
  assert.deepStrictEqual(counted("teal"), ["teal"]);
  assert.deepStrictEqual(counted("pink"), ["pink", "retagged"]);
  assert.deepStrictEqual(counted("lime"), []);
  assert.strictEqual(counted(null).length, 5);
});

test("a pause by session tag sends the tag and leaves the report of it", async () => {
  const page = await loaded(session());
  void page.pauseAll(false, "teal");
  assert.deepStrictEqual(page.posts(), [
    ["api/pauses", { force: false, tag: "teal" }],
  ]);
  await page.last().answer({
    asked: [],
    held: [],
    notReached: [],
    leftAlone: { idle: 0, alreadyPaused: 0, cannotBePaused: 0, starting: 0 },
  });
  await page.last().answer({ sessions: [session()] });
  page.store.pauseTarget.value = "pink";
  assert.deepStrictEqual(page.store.pauseAllReport.value, [
    "No session tagged teal is working.",
  ]);
});

test.each([
  ["while the host is away", "ready", true],
  ["on the kept board", "kept", false],
] as const)(
  "nothing is pressed, silenced or paused %s",
  async (_when, phase, offline) => {
    const page = await loaded(session({ items: [DECISION] }));
    page.board.phase.value = phase;
    page.board.offline.value = offline;

    await page.pauseSession(SID, false);
    await page.resumeSession(SID);
    await page.startAgain(SID);
    page.setSilenced(SID, true);
    await page.pauseAll(false, null);
    page.openResumeSheet(SID);

    assert.deepStrictEqual(page.requests, []);
    assert.strictEqual(page.underWay(), undefined);
    assert.deepStrictEqual(page.rows.pendingSilences.value, {});
    assert.strictEqual(page.silenced(), false);
    assert.strictEqual(page.store.pausingAll.value, false);
    assert.strictEqual(page.store.resumeSheet.value, null);
  },
);

test("the sheet sends one resumed start and closes when it is made", async () => {
  const ended = session({ live: false });
  const page = await loaded(ended);
  page.openResumeSheet(SID);
  void page.resumeFromSheet(SID, { location: "host" });
  void page.resumeFromSheet(SID, { location: "host" });
  assert.deepStrictEqual(page.posts(), [
    [PATH + "/resumed-start", { location: "host" }],
  ]);
  assert.strictEqual(page.store.resumeSheet.value, SID);

  await page.last().answer({ name: "shop" });
  await page.last().answer({ sessions: [ended] });
  assert.strictEqual(page.store.resumeSheet.value, null);
});

test("the sheet stays open over a start that failed, and a new one says nothing of it", async () => {
  const ended = session({ live: false });
  const page = await loaded(ended);
  page.openResumeSheet(SID);
  void page.resumeFromSheet(SID, { location: "cage", mode: "plan" });
  await page.last().answer({ error: "no room" }, 503);
  await page.last().answer({ sessions: [ended] });
  assert.strictEqual(page.store.resumeSheet.value, SID);
  assert.strictEqual(page.outcome()?.words, "Could not be resumed: no room");

  page.closeResumeSheet();
  page.openResumeSheet(SID);
  assert.strictEqual(page.outcome(), undefined);
});

test("the sheet to resume a session is open for one of them", async () => {
  const page = await loaded(session());
  page.openResumeSheet(SID);
  assert.strictEqual(page.store.resumeSheet.value, SID);
  page.closeResumeSheet();
  assert.strictEqual(page.store.resumeSheet.value, null);
});
