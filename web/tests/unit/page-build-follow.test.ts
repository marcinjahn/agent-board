import assert from "node:assert";
import { signal } from "@preact/signals";
import type { VNode } from "preact";
import { afterEach, beforeEach, test, vi } from "vitest";

import type { DeployEntry, Item, Session } from "../../src/payloads.ts";
import { KEEP_PAGE, keptPagePrefix } from "../../src/rules/page-build.ts";
import type { SentMessage } from "../../src/rules/sent-messages.ts";
import type * as Server from "../../src/server.ts";

const PAGE = "https://mypc.tail1234.ts.net/a/";

const MOCKED = [
  "../../src/server.ts",
  "../../src/stores/board.ts",
  "../../src/board-reading.ts",
  "../../src/deploys-reading.ts",
  "../../src/page.tsx",
  "../../src/terminal.ts",
  "preact/hooks",
];

beforeEach(() => {
  vi.resetModules();
  vi.useFakeTimers();
});

function takeBackStandIns(): void {
  vi.unstubAllGlobals();
  for (const module of MOCKED) vi.doUnmock(module);
}

afterEach(() => {
  vi.useRealTimers();
  takeBackStandIns();
});

class TextArea {
  value = "";
}

class Input {
  value = "";
  selectionStart: number | null = 0;
}

/* The listeners of the window or the document. */
function eventTarget() {
  const listeners: [string, (event: object) => void][] = [];
  return {
    addEventListener: (type: string, listener: (event: object) => void) => {
      listeners.push([type, listener]);
    },
    fire(type: string, event: object = {}) {
      for (const [name, listener] of listeners)
        if (name === type) listener(event);
    },
  };
}

/* A channel whose answer arrives without waiting for a timer. */
class Channel {
  port1 = {
    onmessage: null as ((event: { data: unknown }) => void) | null,
    close() {},
  };
  port2 = {
    postMessage: (data: unknown) =>
      queueMicrotask(() => this.port1.onmessage?.({ data })),
  };
}

function documentOf(build: string): string {
  return `<script type="module" src="./assets/${build}.js"></script>
    <link rel="stylesheet" href="./assets/${build}.css">`;
}

type Answer = {
  html: string;
  status?: number;
  redirected?: boolean;
  content?: string;
};

/* A page that runs the page build "old" in a window whose session storage is `session`, before
   anything follows the host. The host serves `state.host`, a page build by name or another answer,
   and is away with null; the worker acknowledges a keep and gives `state.kept` as its result, or none
   with null, while one that is `state.older` says nothing at all. */
async function opened({
  running = "old",
  session = new Map<string, string>(),
  sessionRefused = false,
  worker = true,
  registration = "accepted",
}: {
  running?: string;
  session?: Map<string, string>;
  sessionRefused?: boolean;
  worker?: boolean;
  registration?: "accepted" | "refused" | "unsupported";
} = {}) {
  const state = {
    host: "new" as string | Answer | null,
    /* What the host's answer waits for. */
    held: null as Promise<void> | null,
    kept: "kept" as string | null,
    older: false,
    writing: false,
    asked: 0,
    keeps: 0,
    reloads: 0,
    registered: [] as string[],
    cacheNames: [] as string[],
  };
  const offline = signal(false);
  const lastRead = signal<number | null>(null);
  const sessions = signal<Session[]>([]);
  const itemsBy = signal<Record<string, Item[]>>({});

  vi.doMock("../../src/stores/board.ts", async (importOriginal) => ({
    ...(await importOriginal<object>()),
    phase: signal("ready"),
    offline,
    lastRead,
    sessions,
    itemsBy,
    starting: signal([]),
  }));
  const server = await vi.importActual<typeof Server>("../../src/server.ts");
  vi.doMock("../../src/server.ts", () => ({
    ...server,
    writeUnderWay: () => state.writing || server.writeUnderWay(),
    async request(path: string) {
      assert.strictEqual(path, "./");
      state.asked++;
      await state.held;
      const { host } = state;
      if (host === null) throw new TypeError("Failed to fetch");
      const {
        html,
        status = 200,
        redirected = false,
        content = "text/html; charset=utf-8",
      } = typeof host === "string" ? { html: documentOf(host) } : host;
      return {
        ok: status >= 200 && status < 300,
        redirected,
        headers: new Headers({ "Content-Type": content }),
        text: async () => html,
      };
    },
  }));

  const page = {
    ...eventTarget(),
    hidden: false,
    activeElement: null as object | null,
    querySelectorAll: (selector: string) =>
      selector.startsWith("script")
        ? [{ src: `${PAGE}assets/${running}.js` }]
        : [{ href: `${PAGE}assets/${running}.css` }],
  };
  const caches = {
    keys: async () => [...state.cacheNames],
    async delete(name: string) {
      state.cacheNames = state.cacheNames.filter((other) => other !== name);
      return true;
    },
  };
  const sessionStorage = {
    getItem: (key: string) => session.get(key) ?? null,
    setItem: (key: string, value: string) => session.set(key, value),
    removeItem: (key: string) => session.delete(key),
  };
  const window = {
    ...eventTarget(),
    caches,
    get sessionStorage() {
      if (sessionRefused) throw new Error("refused");
      return sessionStorage;
    },
  };
  const active = {
    postMessage(message: unknown, [port]: Channel["port2"][]) {
      assert.deepStrictEqual(message, { type: KEEP_PAGE });
      state.keeps++;
      if (state.older) return;
      port?.postMessage({ acknowledged: true });
      if (state.kept !== null) port?.postMessage({ result: state.kept });
    },
  };
  vi.stubGlobal("window", window);
  vi.stubGlobal("document", page);
  vi.stubGlobal("location", {
    href: PAGE + "#s1",
    reload: () => state.reloads++,
  });
  vi.stubGlobal("caches", caches);
  vi.stubGlobal("MessageChannel", Channel);
  vi.stubGlobal("HTMLTextAreaElement", TextArea);
  vi.stubGlobal("HTMLInputElement", Input);
  vi.stubGlobal(
    "navigator",
    registration === "unsupported"
      ? {}
      : {
          serviceWorker: {
            async register(address: string) {
              state.registered.push(address);
              if (registration === "refused") throw new Error("not allowed");
            },
            getRegistration: async () => (worker ? { active } : undefined),
          },
        },
  );

  return {
    state,
    session,
    window,
    page,
    offline,
    lastRead,
    sessions,
    itemsBy,
    Page: await import("../../src/page-build.ts"),
    Rows: await import("../../src/stores/rows.ts"),
    Layout: await import("../../src/stores/layout.ts"),
    Images: await import("../../src/stores/images.ts"),
    Messages: await import("../../src/stores/messages.ts"),
    StartForm: await import("../../src/stores/start-form.ts"),
    Terminal: await import("../../src/stores/terminal.ts"),
    Modals: await import("../../src/modal-stack.ts"),
  };
}

type Opened = Awaited<ReturnType<typeof opened>>;

/* Lets everything go on that waits for no timer. */
const settled = () => vi.advanceTimersByTimeAsync(0);

async function readBoard({ lastRead }: Opened): Promise<void> {
  lastRead.value = (lastRead.value ?? 0) + 1;
  await settled();
}

const DECISION: Item = { id: "loan-period", kind: "decision", status: "open" };
const ANSWERED: Item = { ...DECISION, user: { answer: "Six weeks" } };

/* Has the board list session s1, which takes messages and has a live Control view, with `items`. */
function listSession(
  { sessions, itemsBy }: Opened,
  session: Partial<Session> = {},
  items: Item[] = [],
): void {
  sessions.value = [
    {
      id: "s1",
      needsYou: 0,
      live: true,
      controllable: true,
      takesMessages: true,
      items,
      ...session,
    },
  ];
  itemsBy.value = { s1: items };
}

function listNoSession({ sessions, itemsBy }: Opened): void {
  sessions.value = [];
  itemsBy.value = {};
}

const ENDED = { live: false, controllable: false, takesMessages: undefined };
const ONLY_CONTROL = { takesMessages: false };
const ONLY_MESSAGES = { controllable: false };

function typeAnswer(run: Opened, item: Item = DECISION): void {
  listSession(run, {}, [item]);
  run.Rows.drafts.value = { "s1/loan-period": "Five weeks" };
}

function typeMessage(run: Opened, session: Partial<Session> = {}): void {
  listSession(run, session);
  run.Messages.draftOf("s1").value = "Go on";
}

function leaveMessage(
  run: Opened,
  state: SentMessage["state"],
  session: Partial<Session> = {},
): void {
  listSession(run, session);
  run.Messages.sent.value = {
    s1: [{ key: 1, text: "Go on", id: "m1", state, error: "", answeredAt: 1 }],
  };
}

const IMAGE = new File([], "shelf.png");

function addImage(run: Opened): void {
  listSession(run);
  run.Terminal.controlSid.value = "s1";
  run.Images.pending.value.add([IMAGE]);
}

function leaveImage(run: Opened): void {
  listSession(run);
  const image = run.Images.pending.value.enter(IMAGE);
  run.Terminal.imagesLeft.value = { sid: "s1", images: [image] };
}

test("a page that runs the host's page build stays as it is", async () => {
  const run = await opened({ running: "new" });

  run.Page.followPageBuild();
  await settled();

  assert.strictEqual(run.state.asked, 1);
  assert.strictEqual(run.state.keeps, 0);
  assert.strictEqual(run.state.reloads, 0);
});

test("a new page build is kept, and the page reloads for it once", async () => {
  const run = await opened();

  run.Page.followPageBuild();
  await settled();
  assert.strictEqual(run.state.keeps, 1);
  assert.strictEqual(run.state.reloads, 1);

  await readBoard(run);
  run.page.fire("visibilitychange");
  await settled();
  assert.strictEqual(run.state.reloads, 1);
});

test("a window that still runs the old page build after its reload does not reload again", async () => {
  const { Page, session } = await opened();
  Page.followPageBuild();
  await settled();

  vi.resetModules();
  const again = await opened({ session });
  again.Page.followPageBuild();
  await settled();

  assert.strictEqual(again.state.asked, 1);
  assert.strictEqual(again.state.reloads, 0);

  again.state.host = "newer";
  again.page.fire("visibilitychange");
  await settled();
  assert.strictEqual(again.state.reloads, 1);
});

test("a host that goes back to an earlier page build and on again is followed each time", async () => {
  const session = new Map<string, string>();

  for (const [running, host, reloads] of [
    ["old", "new", 1],
    ["new", "new", 0],
    ["new", "old", 1],
    ["old", "old", 0],
    ["old", "new", 1],
  ] as const) {
    vi.resetModules();
    const run = await opened({ running, session });
    run.state.host = host;
    run.Page.followPageBuild();
    await settled();
    assert.strictEqual(run.state.reloads, reloads, `${running} to ${host}`);
  }
});

for (const [name, host] of [
  ["a host that is away", null],
  ["a failing host", { html: documentOf("new"), status: 502 }],
  ["a redirect", { html: documentOf("new"), redirected: true }],
  ["text that is no HTML", { html: documentOf("new"), content: "text/plain" }],
  ["a sign-in page", { html: "<title>Sign in</title>" }],
] satisfies [string, Answer | null][]) {
  test(`${name} says nothing about the page build`, async () => {
    const run = await opened();
    run.state.host = host;

    run.Page.followPageBuild();
    await settled();

    assert.strictEqual(run.state.asked, 1);
    assert.strictEqual(run.state.keeps, 0);
    assert.strictEqual(run.state.reloads, 0);
  });
}

test("a device that stores no page still gets the new page build", async () => {
  const run = await opened();
  run.state.kept = "refused";

  run.Page.followPageBuild();
  await settled();

  assert.strictEqual(run.state.reloads, 1);
});

for (const [name, options] of [
  ["without a worker", { worker: false }],
  ["whose browser has no workers", { registration: "unsupported" }],
  ["whose worker is refused", { registration: "refused", worker: false }],
] as const) {
  test(`a page ${name} still gets the new page build`, async () => {
    const run = await opened(options);

    run.Page.followPageBuild();
    await settled();

    assert.strictEqual(run.state.keeps, 0);
    assert.strictEqual(run.state.reloads, 1);
  });
}

test("a keep that the host left unanswered is tried again at the next return", async () => {
  const run = await opened();
  run.state.kept = "unanswered";
  run.Page.followPageBuild();
  await settled();
  await readBoard(run);
  assert.strictEqual(run.state.reloads, 0);

  run.state.kept = "kept";
  run.page.fire("visibilitychange");
  await settled();

  assert.strictEqual(run.state.reloads, 1);
});

test("a worker that acknowledges a keep and then says nothing for ten seconds is asked again at the next return", async () => {
  const run = await opened();
  run.state.kept = null;
  run.Page.followPageBuild();
  await settled();
  await vi.advanceTimersByTimeAsync(10000);
  await readBoard(run);
  assert.strictEqual(run.state.keeps, 1);
  assert.strictEqual(run.state.reloads, 0);

  run.state.kept = "kept";
  run.page.fire("visibilitychange");
  await settled();

  assert.strictEqual(run.state.keeps, 2);
  assert.strictEqual(run.state.reloads, 1);
});

test("a worker that acknowledges no keep for ten seconds is passed over, with one reload", async () => {
  const run = await opened();
  run.state.older = true;
  run.Page.followPageBuild();
  await vi.advanceTimersByTimeAsync(9999);
  await readBoard(run);
  assert.strictEqual(run.state.reloads, 0);

  await vi.advanceTimersByTimeAsync(1);
  assert.strictEqual(run.state.reloads, 1);

  for (let round = 0; round < 3; round++) {
    run.page.fire("visibilitychange");
    await vi.advanceTimersByTimeAsync(10000);
    await readBoard(run);
  }
  assert.strictEqual(run.state.keeps, 1);
  assert.strictEqual(run.state.reloads, 1);
});

test("a reload past a worker that acknowledges no keep is held back like any other", async () => {
  const run = await opened();
  run.state.older = true;
  run.state.writing = true;
  run.Page.followPageBuild();
  await vi.advanceTimersByTimeAsync(10000);
  assert.strictEqual(run.state.reloads, 0);

  run.state.writing = false;
  await readBoard(run);

  assert.strictEqual(run.state.reloads, 1);
});

for (const [name, comeBack] of [
  ["a return to the page", ({ page }) => page.fire("visibilitychange")],
  [
    "a page taken out of the browser's memory",
    ({ window }) => window.fire("pageshow", { persisted: true }),
  ],
  [
    "a host that answers again",
    ({ offline }) => {
      offline.value = true;
      offline.value = false;
    },
  ],
] satisfies [string, (run: Opened) => void][]) {
  test(`${name} compares the page builds`, async () => {
    const run = await opened();
    run.state.host = "old";
    run.Page.followPageBuild();
    await settled();
    assert.strictEqual(run.state.asked, 1);

    run.state.host = "new";
    comeBack(run);
    await settled();

    assert.strictEqual(run.state.asked, 2);
    assert.strictEqual(run.state.reloads, 1);
  });
}

test("a page that is hidden, first shown or without its host compares nothing", async () => {
  const run = await opened({ running: "new" });
  run.Page.followPageBuild();
  await settled();

  run.window.fire("pageshow", { persisted: false });
  run.page.hidden = true;
  run.page.fire("visibilitychange");
  run.offline.value = true;
  await settled();

  assert.strictEqual(run.state.asked, 1);
});

test("a page in sight compares at a read of the board once a minute has passed", async () => {
  const run = await opened();
  run.state.host = "old";
  run.Page.followPageBuild();
  await settled();
  run.state.host = "new";

  await vi.advanceTimersByTimeAsync(59999);
  await readBoard(run);
  assert.strictEqual(run.state.asked, 1);

  await vi.advanceTimersByTimeAsync(1);
  assert.strictEqual(run.state.asked, 1);
  await readBoard(run);
  assert.strictEqual(run.state.asked, 2);
  assert.strictEqual(run.state.reloads, 1);

  await readBoard(run);
  assert.strictEqual(run.state.asked, 2);
});

test("a hidden page compares at no read of the board", async () => {
  const run = await opened({ running: "new" });
  run.Page.followPageBuild();
  await settled();

  run.page.hidden = true;
  await vi.advanceTimersByTimeAsync(60000);
  await readBoard(run);

  assert.strictEqual(run.state.asked, 1);
});

test("a read of the board starts no comparison while one is unanswered", async () => {
  const run = await opened({ running: "new" });
  let answer!: () => void;
  run.state.held = new Promise((resolve) => (answer = resolve));
  run.Page.followPageBuild();
  await vi.advanceTimersByTimeAsync(60000);
  await readBoard(run);
  assert.strictEqual(run.state.asked, 1);

  answer();
  await settled();
  await readBoard(run);

  assert.strictEqual(run.state.asked, 2);
});

for (const [name, options, reloads] of [
  ["whose reload is held back", {}, 1],
  ["that cannot remember its reload", { sessionRefused: true }, 0],
] as const) {
  test(`a page ${name} has a page build kept once, however often it compares`, async () => {
    const run = await opened(options);
    run.state.writing = true;
    run.Page.followPageBuild();
    await settled();
    run.state.writing = !("sessionRefused" in options);

    for (let minute = 0; minute < 3; minute++) {
      await vi.advanceTimersByTimeAsync(60000);
      await readBoard(run);
    }
    assert.strictEqual(run.state.asked, 4);
    assert.strictEqual(run.state.keeps, 1);

    run.state.writing = false;
    await readBoard(run);
    assert.strictEqual(run.state.reloads, reloads);
  });
}

for (const [name, hold, release] of [
  [
    "a draft of an answer that is then cleared",
    (run) => typeAnswer(run),
    ({ Rows }) => (Rows.drafts.value = {}),
  ],
  [
    "a draft of an answer to an item then answered elsewhere",
    (run) => typeAnswer(run),
    (run) => listSession(run, {}, [ANSWERED]),
  ],
  [
    "a draft of an answer to an item then closed",
    (run) => typeAnswer(run),
    (run) => listSession(run, {}, [{ ...DECISION, status: "done" }]),
  ],
  [
    "a draft of an answer to an item that then leaves the board",
    (run) => typeAnswer(run),
    (run) => listSession(run),
  ],
  [
    "a draft in the form to change an answer, which is then left,",
    (run) => {
      typeAnswer(run, ANSWERED);
      run.Rows.editing.value = { "s1/loan-period": true };
    },
    ({ Rows }) => (Rows.editing.value = {}),
  ],
  [
    "a draft in the form to change an answer whose item then leaves the board",
    (run) => {
      typeAnswer(run, ANSWERED);
      run.Rows.editing.value = { "s1/loan-period": true };
    },
    (run) => listSession(run),
  ],
  [
    "a message not sent",
    (run) => typeMessage(run),
    ({ Messages }) => (Messages.draftOf("s1").value = ""),
  ],
  [
    "a message not sent to a session that then ends",
    (run) => typeMessage(run),
    (run) => listSession(run, ENDED),
  ],
  [
    "a message not sent to a session that then leaves the board",
    (run) => typeMessage(run),
    listNoSession,
  ],
  [
    "a message not sent to a session that has only its Control view",
    (run) => typeMessage(run, ONLY_CONTROL),
    (run) => listSession(run, { ...ONLY_CONTROL, controllable: false }),
  ],
  [
    "a message not sent to a session that only takes messages",
    (run) => typeMessage(run, ONLY_MESSAGES),
    (run) => listSession(run, { ...ONLY_MESSAGES, takesMessages: false }),
  ],
  [
    "a failed message to a session that then ends",
    (run) => leaveMessage(run, "failed"),
    (run) => listSession(run, ENDED),
  ],
  [
    "a message still being sent after its request was answered",
    (run) => leaveMessage(run, "sending"),
    (run) => leaveMessage(run, "delivered"),
  ],
  [
    "a message still being sent to a session that has ended",
    (run) => leaveMessage(run, "sending", ENDED),
    (run) => leaveMessage(run, "unknown", ENDED),
  ],
  [
    "an image in the message box of a session that then ends",
    addImage,
    (run) => listSession(run, ENDED),
  ],
  [
    "an image left behind for a session that then ends",
    leaveImage,
    (run) => listSession(run, ENDED),
  ],
  [
    "text in a focused field",
    ({ page }) =>
      (page.activeElement = Object.assign(new TextArea(), { value: "text" })),
    ({ page }) => (page.activeElement = null),
  ],
  [
    "a start form put aside",
    ({ StartForm }) =>
      (StartForm.start.value = { form: "hidden", generation: 1 }),
    ({ StartForm }) =>
      (StartForm.start.value = { form: "closed", generation: 2 }),
  ],
  [
    "an open menu",
    ({ Layout }) => (Layout.menuOpen.value = true),
    ({ Layout }) => (Layout.menuOpen.value = false),
  ],
  [
    "a write without an answer",
    ({ state }) => (state.writing = true),
    ({ state }) => (state.writing = false),
  ],
  [
    "an image being sent",
    ({ Images }) => (Images.sending.value = true),
    ({ Images }) => (Images.sending.value = false),
  ],
] satisfies [string, (run: Opened) => unknown, (run: Opened) => unknown][]) {
  test(`${name} holds the reload back until a later read of the board`, async () => {
    const run = await opened();
    hold(run);
    run.Page.followPageBuild();
    await settled();
    await readBoard(run);
    assert.strictEqual(run.state.keeps, 1);
    assert.strictEqual(run.state.reloads, 0);

    release(run);
    await readBoard(run);
    await readBoard(run);

    assert.strictEqual(run.state.reloads, 1);
  });
}

test("an open dialog holds the reload back until it is closed", async () => {
  const run = await opened();
  const dialog = { open: true, isConnected: true };
  run.Modals.noteModalOpened(dialog as HTMLDialogElement);
  run.Page.followPageBuild();
  await settled();
  assert.strictEqual(run.state.reloads, 0);

  dialog.open = false;
  await readBoard(run);

  assert.strictEqual(run.state.reloads, 1);
});

const DEPLOY: DeployEntry = {
  url: "https://github.com/harbour/ferry-times/pull/12",
  repo: "ferry-times",
  number: 12,
  title: "Show the winter timetable",
  id: "7",
  owner: "harbour",
  order: 1,
  state: "queued",
  requestedBy: "owner",
  requestedAt: "2026-03-04T10:00:00Z",
  signals: [],
  runs: [],
  lines: [],
  section: "waiting",
  can: ["go_on", "note", "call_off", "resend"],
};

/* The deploys of a page that has read a board and the queue. A sheet is drawn by hand into a dialog of
   its own: there is no document, and its effects run at once. */
async function openedAtDeploys() {
  vi.doMock("../../src/page.tsx", () => ({}));
  vi.doMock("../../src/terminal.ts", () => ({}));
  vi.doMock("../../src/board-reading.ts", () => ({ refresh: async () => {} }));
  vi.doMock("../../src/deploys-reading.ts", () => ({
    readDeploys: async () => {},
  }));
  vi.doMock("preact/hooks", async (importOriginal) => ({
    ...(await importOriginal<object>()),
    useRef: (current: unknown) => ({ current }),
    useState: (value: unknown) => [value, () => {}],
    useLayoutEffect: (effect: () => void) => effect(),
  }));
  const run = await opened();
  const Store = await import("../../src/stores/deploys.ts");
  Store.answer.value = {
    stamp: "1",
    hub: { state: "none", needing: 0, canStart: false },
    entries: [DEPLOY],
    offers: [],
  };
  vi.stubGlobal("matchMedia", () => ({ ...eventTarget(), matches: false }));
  const { Sheet } = await import("../../src/components/sheet.tsx");

  function sheetOf(draw: () => VNode<object>) {
    const element = {
      open: false,
      isConnected: true,
      showModal: () => (element.open = true),
      close: () => (element.open = false),
    };
    const dialogRef = { current: element as unknown as HTMLDialogElement };
    const redraw = () =>
      Sheet({ ...(draw().props as Parameters<typeof Sheet>[0]), dialogRef });
    redraw();
    return redraw;
  }

  return { run, Store, sheetOf };
}

/* The first import of a module compiles it and all it imports, which on a busy machine can outlast
   the time a test is given, so what the tests import is imported once before them. */
await openedAtDeploys();
await import("../../src/components/deploy-entry.tsx");
await import("../../src/components/deploy-form.tsx");
await import("../../src/components/page.tsx");
await import("../../src/components/row-values.ts");
await import("../../src/deploys-presses.ts");
takeBackStandIns();

test("the open sheet of a deploy holds the reload back, and a draft of its note left in the closed one does not", async () => {
  const { run, Store, sheetOf } = await openedAtDeploys();
  const { DeployEntrySheet } =
    await import("../../src/components/deploy-entry.tsx");
  Store.opened.value = DEPLOY.id;
  Store.noteDrafts.value = { [DEPLOY.id]: "after noon" };
  const redraw = sheetOf(() => DeployEntrySheet({ timeLabels: 0 }));
  run.Page.followPageBuild();
  await settled();
  await readBoard(run);
  assert.strictEqual(run.state.reloads, 0);

  Store.opened.value = null;
  redraw();
  await readBoard(run);

  assert.deepStrictEqual(Store.noteDrafts.value, { [DEPLOY.id]: "after noon" });
  assert.strictEqual(run.state.reloads, 1);
});

test("the open form of a deploy holds the reload back until it is closed", async () => {
  const { run, Store, sheetOf } = await openedAtDeploys();
  const { DeployForm } = await import("../../src/components/deploy-form.tsx");
  Store.asking.value = { target: DEPLOY, about: DEPLOY.url };
  const redraw = sheetOf(DeployForm);
  run.Page.followPageBuild();
  await settled();
  await readBoard(run);
  assert.strictEqual(run.state.reloads, 0);

  Store.asking.value = null;
  redraw();
  await readBoard(run);

  assert.strictEqual(run.state.reloads, 1);
});

test("the open view of the usage and the machine holds the reload back until it is closed", async () => {
  const { run, sheetOf } = await openedAtDeploys();
  const { Page } = await import("../../src/components/page.tsx");
  const { readRowValues } = await import("../../src/components/row-values.ts");
  let usageOpen = true;
  const redraw = sheetOf(() => {
    const drawn = Page({
      usageOpen,
      handleValues: {},
      rowValues: readRowValues(),
    } as Parameters<typeof Page>[0]);
    const parts = drawn.props.children as VNode<{ id?: string }>[];
    return parts.find((part) => part?.props?.id === "usage-details")!;
  });
  run.Page.followPageBuild();
  await settled();
  await readBoard(run);
  assert.strictEqual(run.state.reloads, 0);

  usageOpen = false;
  redraw();
  await readBoard(run);

  assert.strictEqual(run.state.reloads, 1);
});

test("a press on a deploy holds the reload back until the host has answered it", async () => {
  const { run } = await openedAtDeploys();
  const { pressEntry } = await import("../../src/deploys-presses.ts");
  let answer!: (response: Response) => void;
  const fetched = vi.fn(
    () => new Promise<Response>((resolve) => (answer = resolve)),
  );
  vi.stubGlobal("fetch", fetched);
  pressEntry(DEPLOY, "go_on");
  assert.strictEqual(fetched.mock.calls.length, 1);
  run.Page.followPageBuild();
  await settled();
  await readBoard(run);
  assert.strictEqual(run.state.reloads, 0);

  answer(new Response("{}"));
  await settled();
  await readBoard(run);

  assert.strictEqual(run.state.reloads, 1);
});

test("a ticked box that has the focus is no text", async () => {
  const run = await opened();
  run.page.activeElement = Object.assign(new Input(), {
    value: "on",
    selectionStart: null,
  });

  run.Page.followPageBuild();
  await settled();

  assert.strictEqual(run.state.reloads, 1);
});

test("a hidden page reloads only when it is seen again", async () => {
  const run = await opened();
  run.page.hidden = true;
  run.Page.followPageBuild();
  await settled();
  await readBoard(run);
  assert.strictEqual(run.state.reloads, 0);

  run.page.hidden = false;
  run.page.fire("visibilitychange");
  assert.strictEqual(run.state.reloads, 1);
});

test("typing in the terminal holds the reload back until it rests for ten seconds", async () => {
  const run = await opened();
  run.Terminal.terminalFocused.value = true;
  run.Page.followPageBuild();
  run.window.fire("keydown");
  await settled();
  await vi.advanceTimersByTimeAsync(9999);
  await readBoard(run);
  assert.strictEqual(run.state.reloads, 0);

  await vi.advanceTimersByTimeAsync(1);
  await readBoard(run);

  assert.strictEqual(run.state.reloads, 1);
});

test("a held reload is dropped once the host serves the running page build again", async () => {
  const run = await opened();
  run.state.writing = true;
  run.Page.followPageBuild();
  await settled();

  run.state.host = "old";
  run.page.fire("visibilitychange");
  await settled();
  run.state.writing = false;
  await readBoard(run);

  assert.strictEqual(run.state.reloads, 0);
});

test("a window that cannot remember its reload is not reloaded", async () => {
  const run = await opened({ sessionRefused: true });

  run.Page.followPageBuild();
  await settled();

  assert.strictEqual(run.state.keeps, 1);
  assert.strictEqual(run.state.reloads, 0);
});

test("the worker is registered at every start, also in a browser without push", async () => {
  const run = await opened({ running: "new" });

  run.Page.followPageBuild();
  await settled();

  assert.strictEqual("PushManager" in run.window, false);
  assert.deepStrictEqual(run.state.registered, ["service-worker.js"]);
});

test("the kept page of this board is deleted and nothing else", async () => {
  const run = await opened();
  const others = [keptPagePrefix("/") + "files", "another app"];
  run.state.cacheNames = [
    keptPagePrefix("/a/") + "build:1",
    ...others,
    keptPagePrefix("/a/") + "files",
  ];

  await run.Page.deleteKeptPage();

  assert.deepStrictEqual(run.state.cacheNames, others);
});
