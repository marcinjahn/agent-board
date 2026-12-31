/* What a tapped notification does to the address and the history of the window it is opened in, and
   where the top bar's arrow leads from there. */

import assert from "node:assert";
import { afterEach, beforeEach, test, vi } from "vitest";

import { BrowserHistory } from "./browser-history.ts";

const MOCKED = [
  "preact",
  "../../src/components/phone-bar.tsx",
  "../../src/components/sessions-list.tsx",
  "../../src/needs-you.ts",
  "../../src/place.ts",
  "../../src/redraw.ts",
  "../../src/sheet-place.ts",
  "../../src/terminal.ts",
  "../../src/view-details.ts",
];

beforeEach(() => vi.resetModules());
afterEach(withoutStandIns);

function withoutStandIns() {
  vi.unstubAllGlobals();
  for (const module of MOCKED) vi.doUnmock(module);
}

/* Long enough for a read of the board and for going back after it. */
const settled = async () => {
  for (let turn = 0; turn < 6; turn++)
    await new Promise((resolve) => setTimeout(resolve));
};

const SESSIONS = ["a", "b"].map((id) => ({
  id,
  live: true,
  controllable: true,
  updatedAt: "2026-01-01T00:00:00Z",
  items: [{ id: "one", title: "One", kind: "action", status: "open" }],
}));

/* The page on a phone, started at the address and drawn nowhere, with its first board read. */
async function started(hash = "") {
  const browser = new BrowserHistory(hash);
  vi.stubGlobal("fetch", () =>
    Promise.resolve(new Response(JSON.stringify({ sessions: SESSIONS }))),
  );
  vi.stubGlobal("HTMLElement", class {});
  const wrap = {
    getAttribute: (name: string) =>
      name === "data-arrangement" ? "phone" : null,
    setAttribute() {},
    removeAttribute() {},
    getAnimations: () => [],
  };
  vi.stubGlobal("document", {
    visibilityState: "visible",
    activeElement: null,
    getElementById: () => null,
    querySelector: (selector: string) => (selector === ".wrap" ? wrap : null),
    querySelectorAll: () => [],
    addEventListener: () => {},
  });
  vi.stubGlobal("history", browser);
  vi.stubGlobal("location", browser.location);
  vi.stubGlobal("window", {
    localStorage: { getItem: () => null, setItem() {}, removeItem() {} },
    addEventListener: browser.addEventListener,
  });
  vi.stubGlobal("matchMedia", () => ({
    matches: false,
    addEventListener() {},
  }));
  vi.doMock("preact", async (original) => ({
    ...(await original<typeof import("preact")>()),
    render: () => {},
  }));
  vi.doMock("../../src/components/phone-bar.tsx", async (original) => ({
    ...(await original<object>()),
    focusBackButton: () => {},
  }));
  vi.doMock("../../src/components/sessions-list.tsx", async (original) => ({
    ...(await original<object>()),
    focusTab: () => {},
  }));
  vi.doMock("../../src/needs-you.ts", () => ({
    showNeedsYouCount: () => {},
    hideNeedsYouCount: () => {},
  }));
  vi.doMock("../../src/place.ts", () => ({
    keepPlace: (change: () => void) => change(),
    openRows: () => [],
  }));
  /* Of a redraw, only what it does to the lists, which have the row that a tap opens. */
  let readAnew = () => {};
  vi.doMock("../../src/redraw.ts", () => ({
    redraw: () => readAnew(),
    requestRedraw: () => readAnew(),
  }));
  vi.doMock("../../src/sheet-place.ts", () => ({ placeSheet: () => {} }));
  vi.doMock("../../src/terminal.ts", () => ({
    handOverTerminal: () => {},
    resumeTerminal: () => {},
    showTerminalState: () => {},
    terminalConnection: () => null,
  }));
  vi.doMock("../../src/view-details.ts", () => ({
    reviewDetails: () => {},
    askForDetails: () => {},
  }));

  const layout = await import("../../src/stores/layout.ts");
  layout.arrangement.value = "phone";
  const drawing = await import("../../src/stores/drawing.ts");
  const opened = await import("../../src/stores/opened.ts");
  const selection = await import("../../src/stores/selection.ts");
  const tap = await import("../../src/stores/tap.ts");
  const reading = await import("../../src/board-reading.ts");
  const sessions = await import("../../src/open-session.ts");
  await import("../../src/page.tsx");
  const { openHistory } = await import("../../src/page-history.ts");
  const { readLists } = await import("../../src/overview-lists.ts");
  const { currentSession } = await import("../../src/sessions.ts");
  readAnew = () => {
    const session = currentSession();
    drawing.lists.value = session
      ? readLists(session, drawing.lists.value)
      : null;
  };

  reading.followAddress();
  openHistory();
  await reading.refresh();
  await settled();
  return {
    browser,
    reading,
    shown: () => selection.sid.value,
    /** The item that is open by itself, once the tap has landed. */
    item: () => {
      /* Its row is marked for longer than the case lasts. */
      tap.pointedAt.value = null;
      return opened.opened.value?.key ?? null;
    },
    arrow: async () => {
      sessions.leaveSession();
      await settled();
    },
  };
}

/* The first loading of the page's modules takes far longer than any case, so none has it in its own
   time. */
await started();
withoutStandIns();

async function itemKey(): Promise<string> {
  const follow = await import("../../src/rules/session-follow.ts");
  return follow.itemKey("a", "one");
}

test("a tap told by the worker replaces the address, and the arrow replaces it with the list's", async () => {
  const page = await started();
  page.reading.openTappedNotice({ sid: "a", view: null, item: "one" });
  await settled();
  assert.strictEqual(page.shown(), "a");
  assert.strictEqual(page.item(), await itemKey());
  assert.deepStrictEqual(page.browser.hashes, ["#a"]);
  assert.strictEqual(page.browser.pushes, 0);

  await page.arrow();
  assert.strictEqual(page.shown(), null);
  assert.deepStrictEqual(page.browser.hashes, [""]);
  assert.strictEqual(page.browser.returns, 0);
});

test("an address that the system opens in the window is replaced, and by the arrow with the list's", async () => {
  const page = await started();
  page.browser.type("#a/item/one");
  await settled();
  assert.strictEqual(page.shown(), "a");
  assert.strictEqual(page.item(), await itemKey());
  /* The second entry is the browser's own, of the address that was opened. */
  assert.deepStrictEqual(page.browser.hashes, ["", "#a"]);
  assert.strictEqual(page.browser.pushes, 0);

  await page.arrow();
  assert.strictEqual(page.shown(), null);
  assert.deepStrictEqual(page.browser.hashes, ["", ""]);
  assert.strictEqual(page.browser.returns, 0);
});

/* As at every start at a session on a phone, the list is put beneath it, and the arrow goes there. */
test("a window that starts at the address has the list beneath it, and landing adds no entry", async () => {
  const page = await started("#a/item/one");
  assert.strictEqual(page.shown(), "a");
  assert.strictEqual(page.item(), await itemKey());
  assert.deepStrictEqual(page.browser.hashes, ["", "#a"]);
  assert.strictEqual(page.browser.pushes, 1);

  await page.arrow();
  assert.strictEqual(page.shown(), null);
  assert.strictEqual(page.browser.at, 0);
  assert.strictEqual(page.browser.location.hash, "");
});
