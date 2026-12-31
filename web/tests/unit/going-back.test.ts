import assert from "node:assert";
import { afterEach, beforeEach, describe, test, vi } from "vitest";

import type { Arrangement } from "../../src/rules/page-layout.ts";
import { BrowserHistory } from "./browser-history.ts";

beforeEach(() => vi.resetModules());
afterEach(withoutStandIns);

function withoutStandIns() {
  vi.unstubAllGlobals();
  vi.doUnmock("preact");
  vi.doUnmock("../../src/components/phone-bar.tsx");
  vi.doUnmock("../../src/components/sessions-list.tsx");
  vi.doUnmock("../../src/needs-you.ts");
  vi.doUnmock("../../src/place.ts");
  vi.doUnmock("../../src/redraw.ts");
  vi.doUnmock("../../src/sheet-place.ts");
  vi.doUnmock("../../src/terminal.ts");
  vi.doUnmock("../../src/view-details.ts");
}

/* Long enough for going back twice, one after the other. */
const settled = async () => {
  for (let turn = 0; turn < 6; turn++)
    await new Promise((resolve) => setTimeout(resolve));
};

type Opening = {
  arrangement?: Arrangement;
  hash?: string;
  popstate?: boolean;
  browser?: BrowserHistory;
};

function reloaded(browser: BrowserHistory) {
  browser.unload();
  vi.resetModules();
  return opened({ browser });
}

/* The page with the sessions a and b, drawn nowhere. */
async function opened({
  arrangement = "phone",
  hash = "",
  popstate = true,
  browser = new BrowserHistory(hash, { popstate }),
}: Opening = {}) {
  let ids = ["a", "b"];
  let startAnswer = { status: 200, body: {} };
  vi.stubGlobal("fetch", (path: string) =>
    Promise.resolve(
      path.startsWith("api/board")
        ? new Response(
            JSON.stringify({
              sessions: ids.map((id) => ({
                id,
                live: true,
                controllable: true,
                updatedAt: "2026-01-01T00:00:00Z",
                items: [{ id: "one", title: "One", kind: "report" }],
              })),
            }),
          )
        : new Response(JSON.stringify(startAnswer.body), {
            status: startAnswer.status,
          }),
    ),
  );
  const wrap = {
    getAttribute: (name: string) =>
      name === "data-arrangement" ? layout.arrangement.value : null,
    setAttribute() {},
    removeAttribute() {},
    getAnimations: () => [],
  };
  const nowhere = {
    visibilityState: "visible",
    activeElement: null,
    getElementById: () => null,
    querySelector: (selector: string) => (selector === ".wrap" ? wrap : null),
    querySelectorAll: () => [],
    addEventListener: () => {},
  };
  vi.stubGlobal("HTMLElement", class {});
  vi.stubGlobal("document", nowhere);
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
  /* Of a redraw, only what it does to the lists and to the row that is open by itself. */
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
  layout.arrangement.value = arrangement;
  const selection = await import("../../src/stores/selection.ts");
  const forms = await import("../../src/stores/start-form.ts");
  const reading = await import("../../src/board-reading.ts");
  const sessions = await import("../../src/open-session.ts");
  const page = await import("../../src/page.tsx");
  const { openHistory, tellHistory } =
    await import("../../src/page-history.ts");
  const drawing = await import("../../src/stores/drawing.ts");
  const openedRow = await import("../../src/stores/opened.ts");
  const { closeLostRow, openRow } = await import("../../src/opened-row.ts");
  const { readLists } = await import("../../src/overview-lists.ts");
  const { itemKey } = await import("../../src/rules/session-follow.ts");
  const { currentSession } = await import("../../src/sessions.ts");
  readAnew = () => {
    const session = currentSession();
    const lists =
      session && !session.starting
        ? readLists(session, drawing.lists.value)
        : null;
    drawing.lists.value = lists;
    closeLostRow(lists)();
  };

  reading.followAddress();
  openHistory();
  await reading.refresh();
  await settled();

  const setForm = (form: "shown" | "closed") => {
    forms.start.value = { ...forms.start.value, form };
  };
  return {
    browser,
    layout,
    page,
    reading,
    sessions,
    selection,
    /** What the page shows, as `<session>/<place> <what lies over it>`. */
    shows: () =>
      [
        selection.sid.value === null
          ? "list"
          : `${selection.sid.value}/${selection.place.value}`,
        layout.settingsOpen.value && "settings",
        layout.shortcutsOpen.value && "shortcuts",
        layout.usageOpen.value && "usage",
        layout.menuOpen.value && "menu",
        openedRow.opened.value && "row",
        forms.start.value.form === "shown" && "form",
      ]
        .filter(Boolean)
        .join(" "),
    /** The form is not closed, but out of sight. */
    formPutAside: () => forms.start.value.form === "hidden",
    openSettings: () => page.openSettings(null as never),
    openMenu: () => {
      tellHistory({ what: "opened", over: "sheet" });
      layout.menuOpen.value = true;
    },
    /** Opens the item `id` of the session on screen by itself, and says whether it could. */
    openRow: (by: "press" | "notice" = "press", id = "one") => {
      readAnew();
      const sid = selection.sid.value ?? "";
      return openRow({ sid, kind: "item", key: itemKey(sid, id) }, { by });
    },
    openForm: () => {
      tellHistory({ what: "opened", over: "form" });
      setForm("shown");
    },
    /** The form is there again after a failed start. */
    returnForm: () => {
      setForm("shown");
      tellHistory({ what: "formReturned" });
    },
    start: async (name: string) => {
      sessions.openStartingSession({
        name,
        asked: "/work",
        generation: forms.start.value.generation,
      });
      await settled();
    },
    turn: async (to: Arrangement) => {
      layout.arrangement.value = to;
      tellHistory({ what: "arranged" });
      await settled();
    },
    list: (next: string[]) => {
      ids = next;
    },
    back: async () => {
      browser.travel(-1);
      await settled();
    },
    forward: async () => {
      browser.travel(1);
      await settled();
    },
  };
}

/* The first loading of the page's modules takes far longer than any case, so none has it in its own
   time. */
await opened();
withoutStandIns();

describe("with one pane in sight", () => {
  test("a session entered from the list has one entry, and its places have none", async () => {
    const page = await opened();
    page.sessions.openFromList("a");
    page.sessions.openSession("a", "control");
    assert.deepStrictEqual(page.browser.hashes, ["", "#a/control"]);
    await page.back();
    assert.strictEqual(page.shows(), "list");
    assert.strictEqual(page.browser.at, 0);
  });

  test("the entry is there before the tap is over", async () => {
    const page = await opened();
    page.sessions.openFromList("a");
    assert.strictEqual(page.browser.pushes, 1);
    page.openSettings();
    assert.strictEqual(page.browser.pushes, 2);
  });

  test("a page opened at a session has the list beneath, once", async () => {
    const page = await opened({ hash: "#a/control" });
    assert.deepStrictEqual(page.browser.hashes, ["", "#a/control"]);
    const again = await reloaded(page.browser);
    assert.deepStrictEqual(again.browser.hashes, ["", "#a/control"]);
    assert.strictEqual(again.shows(), "a/control");
    await again.back();
    assert.strictEqual(again.shows(), "list");
  });

  test("the arrow draws the list at once and goes back to its entry", async () => {
    const page = await opened();
    page.sessions.openFromList("a");
    page.sessions.leaveSession();
    assert.strictEqual(page.shows(), "list");
    await settled();
    assert.strictEqual(page.browser.at, 0);
    assert.strictEqual(page.shows(), "list");
    assert.strictEqual(page.browser.returns, 1);
  });

  test("the arrow leads to the list where no entry of the page lies beneath", async () => {
    const page = await opened();
    page.sessions.openSession("a");
    page.sessions.leaveSession();
    await settled();
    assert.strictEqual(page.shows(), "list");
    assert.deepStrictEqual(page.browser.hashes, [""]);
    assert.strictEqual(page.browser.returns, 0);
  });

  test("a session chosen while the page is going back stays, whatever is read meanwhile", async () => {
    const page = await opened();
    page.sessions.openFromList("a");
    page.sessions.leaveSession();
    page.sessions.openFromList("b");
    await page.reading.refresh();
    await settled();
    assert.strictEqual(page.shows(), "b/items");
    assert.strictEqual(page.browser.location.hash, "#b");
  });

  test("a started session takes over the entry of the form, so that back leads to the list", async () => {
    const page = await opened();
    page.openForm();
    await page.start("x");
    assert.strictEqual(page.shows(), "starting:x/control");
    assert.deepStrictEqual(page.browser.hashes, ["", "#starting:x"]);
    assert.strictEqual(page.browser.pushes, 1);
    await page.back();
    assert.strictEqual(page.shows(), "list");
  });

  test("a form that returns after a failed start makes no entry and closes by its button", async () => {
    const page = await opened();
    page.returnForm();
    assert.strictEqual(page.browser.pushes, 0);
    page.page.closeStartForm();
    await settled();
    assert.strictEqual(page.shows(), "list");
    assert.strictEqual(page.browser.returns, 0);
  });

  test("a new address puts the form over the list aside, and one press of back shows the list", async () => {
    const page = await opened();
    page.openForm();
    page.browser.type("#b");
    await settled();
    assert.strictEqual(page.shows(), "b/items");
    assert.strictEqual(page.formPutAside(), true);
    await page.back();
    assert.strictEqual(page.shows(), "list");
    assert.strictEqual(page.formPutAside(), true);
    assert.strictEqual(page.browser.at, 0);
  });

  test("a new address puts the form over a session aside, and going back shows that session without it", async () => {
    const page = await opened();
    page.sessions.openFromList("a");
    page.openForm();
    page.browser.type("#b");
    await settled();
    assert.strictEqual(page.shows(), "b/items");
    assert.strictEqual(page.formPutAside(), true);
    await page.back();
    assert.strictEqual(page.shows(), "a/items");
    assert.strictEqual(page.formPutAside(), true);
  });

  test("a form that returns over the session of a new address closes there and goes back in no entry", async () => {
    const page = await opened();
    page.openForm();
    page.browser.type("#b");
    await settled();
    assert.strictEqual(page.formPutAside(), true);
    page.returnForm();
    assert.strictEqual(page.shows(), "b/items form");
    page.page.closeStartForm();
    await settled();
    assert.strictEqual(page.shows(), "b/items");
    assert.strictEqual(page.browser.returns, 0);
    await page.back();
    assert.strictEqual(page.shows(), "list");
    assert.strictEqual(page.browser.at, 0);
  });

  test("a session that is gone leads to the list, which is not there twice", async () => {
    const page = await opened();
    page.sessions.openFromList("a");
    page.list(["b"]);
    await page.reading.refresh();
    await settled();
    assert.strictEqual(page.shows(), "list");
    assert.strictEqual(page.browser.at, 0);
  });

  test("the settings take over the entry of the menu they are opened from", async () => {
    const page = await opened();
    page.sessions.openFromList("a");
    page.openMenu();
    page.openSettings();
    assert.strictEqual(page.shows(), "a/items settings");
    assert.strictEqual(page.browser.entries.length, 3);
    await page.back();
    assert.strictEqual(page.shows(), "a/items");
  });
});

describe("side by side", () => {
  const arrangement = "desk";

  test("sessions and places make no entry, and back closes what lies over the page", async () => {
    const page = await opened({ arrangement, hash: "#a" });
    page.sessions.openFromList("b");
    page.sessions.openSession("a", "control");
    assert.deepStrictEqual(page.browser.hashes, ["#a/control"]);
    page.page.openShortcuts();
    await page.back();
    assert.strictEqual(page.shows(), "a/control");
  });

  test("the entry of the form is gone before the started session replaces the address", async () => {
    const page = await opened({ arrangement, hash: "#a" });
    page.openForm();
    await page.start("x");
    assert.strictEqual(page.shows(), "starting:x/control");
    assert.strictEqual(page.browser.at, 0);
    assert.strictEqual(page.browser.location.hash, "#starting:x");
  });

  test("an address without a session keeps the one on screen and is corrected", async () => {
    const page = await opened({ arrangement, hash: "#a" });
    page.browser.type("");
    await settled();
    assert.strictEqual(page.shows(), "a/items");
    assert.deepStrictEqual(page.browser.hashes, ["#a", "#a"]);
    await page.back();
    assert.strictEqual(page.shows(), "a/items");
    assert.strictEqual(page.browser.at, 0);
  });

  test("a session entered on a phone gives its entry back, once nothing lies over it", async () => {
    const page = await opened();
    page.sessions.openFromList("a");
    page.openSettings();
    await page.turn(arrangement);
    assert.strictEqual(page.shows(), "a/items settings");
    page.page.closeSettings();
    await settled();
    assert.strictEqual(page.shows(), "a/items");
    assert.strictEqual(page.browser.at, 0);
    assert.strictEqual(page.browser.location.hash, "#a");
  });
});

describe.each([true, false])("with popstate %s", (popstate) => {
  test("what the page closes itself takes its entry back once", async () => {
    const page = await opened({ popstate });
    page.sessions.openFromList("a");
    page.openSettings();
    page.page.closeSettings();
    page.page.closeSettings();
    page.page.closeSheets();
    await settled();
    assert.strictEqual(page.browser.returns, 1);
    assert.strictEqual(page.browser.at, 1);
    assert.strictEqual(page.shows(), "a/items");
  });

  test("a notice tapped with the settings open replaces the session beneath them", async () => {
    const page = await opened({ popstate });
    page.sessions.openFromList("a");
    page.openSettings();
    page.page.closeSheets();
    page.sessions.openSession("b");
    await settled();
    await page.reading.refresh();
    await settled();
    assert.strictEqual(page.shows(), "b/items");
    assert.deepStrictEqual(page.browser.hashes.slice(0, 2), ["", "#b"]);
    assert.strictEqual(page.browser.at, 1);
  });

  test("going back closes the settings, at the latest when the board is read", async () => {
    const page = await opened({ popstate });
    page.sessions.openFromList("a");
    page.openSettings();
    await page.back();
    await page.reading.refresh();
    assert.strictEqual(page.shows(), "a/items");
    assert.strictEqual(page.browser.at, 1);
    await page.back();
    assert.strictEqual(page.shows(), "list");
  });
});

test("arriving twice at the same entry changes nothing the second time", async () => {
  const page = await opened();
  page.sessions.openFromList("a");
  page.openSettings();
  await page.back();
  const before = [page.shows(), page.browser.at, ...page.browser.hashes];
  page.browser.raise("popstate");
  page.browser.raise("hashchange");
  await settled();
  assert.deepStrictEqual(
    [page.shows(), page.browser.at, ...page.browser.hashes],
    before,
  );
});

test("going forward to something that was closed opens nothing and is no trap", async () => {
  const page = await opened();
  page.sessions.openFromList("a");
  page.openSettings();
  await page.back();
  await page.forward();
  assert.strictEqual(page.shows(), "a/items");
  await page.back();
  await page.back();
  assert.strictEqual(page.shows(), "list");
  assert.strictEqual(page.browser.at, 0);
});

type Opened = Awaited<ReturnType<typeof opened>>;

const overlays: [string, (page: Opened) => void | Promise<void>][] = [
  ["the form", (page) => page.openForm()],
  ["the settings", (page) => page.openSettings()],
  ["the shortcuts", (page) => page.page.openShortcuts()],
  ["the view of usage", (page) => page.page.openUsage(null as never)],
  ["the menu", (page) => page.openMenu()],
  ["a row", (page) => void page.openRow()],
];

describe.each<Arrangement>(["phone", "desk"])(
  "a row opened by itself in %s",
  (arrangement) => {
    const atSession = async () => {
      const page = await opened({
        arrangement,
        hash: arrangement === "desk" ? "#a" : "",
      });
      if (arrangement === "phone") page.sessions.openFromList("a");
      const { at, pushes } = page.browser;
      return { page, at, pushes };
    };

    test("by a press has its entry before the press is over, and back closes it alone", async () => {
      const { page, at, pushes } = await atSession();
      assert.strictEqual(page.openRow(), true);
      assert.strictEqual(page.browser.pushes, pushes + 1);
      assert.strictEqual(page.shows(), "a/items row");
      await page.back();
      assert.strictEqual(page.shows(), "a/items");
      assert.strictEqual(page.browser.at, at);
      assert.strictEqual(page.browser.returns, 0);
    });

    test("and closed by the page gives its entry back once", async () => {
      const { page, at } = await atSession();
      page.openRow();
      page.page.closeSheets();
      page.page.closeSheets();
      await settled();
      assert.strictEqual(page.shows(), "a/items");
      assert.strictEqual(page.browser.at, at);
      assert.strictEqual(page.browser.returns, 1);
    });

    test("by a tapped notice changes no entry, neither opening nor closing", async () => {
      const { page, at, pushes } = await atSession();
      page.openRow("notice");
      assert.strictEqual(page.shows(), "a/items row");
      page.page.closeSheets();
      await settled();
      assert.strictEqual(page.shows(), "a/items");
      assert.strictEqual(page.browser.at, at);
      assert.strictEqual(page.browser.pushes, pushes);
      assert.strictEqual(page.browser.returns, 0);
    });

    test("closes as another session or place comes on screen", async () => {
      for (const [sid, place] of [
        ["b", "items"],
        ["a", "control"],
      ] as const) {
        const { page, at } = await atSession();
        page.openRow();
        page.sessions.openSession(sid, place);
        await page.reading.refresh();
        await settled();
        assert.strictEqual(page.shows(), `${sid}/${place}`);
        assert.strictEqual(page.browser.at, at);
        withoutStandIns();
        vi.resetModules();
      }
    });

    test("is not there after a reload, and what opens next takes over its entry", async () => {
      const { page: before, at } = await atSession();
      before.openRow();
      const page = await reloaded(before.browser);
      assert.strictEqual(page.shows(), "a/items");
      page.openSettings();
      assert.strictEqual(page.browser.at, at + 1);
      await page.back();
      assert.strictEqual(page.shows(), "a/items");
      assert.strictEqual(page.browser.at, at);
    });

    test("and closed is stepped over on the way back from another address after a reload", async () => {
      const { page: before, at } = await atSession();
      before.openRow();
      const page = await reloaded(before.browser);
      page.browser.type("#b");
      await settled();
      await page.back();
      assert.strictEqual(page.shows(), "a/items");
      assert.strictEqual(page.browser.at, at);
    });

    test("that the lists do not have opens nothing and makes no entry", async () => {
      const { page, pushes } = await atSession();
      assert.strictEqual(page.openRow("press", "unknown"), false);
      assert.strictEqual(page.shows(), "a/items");
      assert.strictEqual(page.browser.pushes, pushes);
    });
  },
);

test("back from a row that a tapped notice opened on a phone leads to the list, without the row", async () => {
  const page = await opened();
  page.sessions.openFromList("a");
  page.openRow("notice");
  await page.back();
  assert.strictEqual(page.shows(), "list");
  assert.strictEqual(page.browser.at, 0);
});

describe("back from a new address to something that the address closed", () => {
  test.each(overlays)(
    "with %s over a session on a phone, every press changes what is in sight",
    async (_name, open) => {
      const page = await opened();
      page.sessions.openFromList("a");
      await open(page);
      page.browser.type("#b");
      page.page.closeSessionMenu();
      await settled();
      assert.strictEqual(page.shows(), "b/items");
      await page.back();
      assert.strictEqual(page.shows(), "a/items");
      assert.strictEqual(page.browser.at, 1);
      await page.back();
      assert.strictEqual(page.shows(), "list");
      assert.strictEqual(page.browser.at, 0);
    },
  );

  test.each([true, false])(
    "on a desk one press leads to the session's own entry, with popstate %s",
    async (popstate) => {
      const page = await opened({
        arrangement: "desk",
        hash: "#a",
        popstate,
      });
      page.openSettings();
      page.browser.type("#b");
      await settled();
      await page.back();
      assert.strictEqual(page.shows(), "a/items");
      assert.strictEqual(page.browser.at, 0);
      assert.strictEqual(page.browser.returns, 1);
    },
  );

  test("the form that a desk leaves open stays there, and the next press closes it", async () => {
    const page = await opened({ arrangement: "desk", hash: "#a" });
    page.openForm();
    page.browser.type("#b");
    await settled();
    await page.back();
    assert.strictEqual(page.shows(), "a/items form");
    assert.strictEqual(page.browser.at, 1);
    await page.back();
    assert.strictEqual(page.shows(), "a/items");
    assert.strictEqual(page.browser.returns, 0);
  });

  test("a reload at the new address changes none of it", async () => {
    const before = await opened();
    before.sessions.openFromList("a");
    before.openSettings();
    before.browser.type("#b");
    await settled();
    const page = await reloaded(before.browser);
    /* A phone opened at an address has the list beneath it. */
    assert.strictEqual(page.shows(), "b/items");
    await page.back();
    assert.strictEqual(page.shows(), "list");
    await page.back();
    assert.strictEqual(page.shows(), "a/items");
    assert.strictEqual(page.browser.at, 1);
  });

  test("another session in the entry beneath is not skipped", async () => {
    const page = await opened({ arrangement: "desk", hash: "#a" });
    page.openSettings();
    await page.back();
    page.sessions.openSession("b");
    await page.forward();
    page.browser.type("#b/control");
    await settled();
    await page.back();
    assert.strictEqual(page.shows(), "a/items");
    assert.strictEqual(page.browser.at, 1);
    assert.deepStrictEqual(page.browser.hashes, ["#b", "#a", "#b/control"]);
    await page.back();
    assert.strictEqual(page.shows(), "b/items");
    assert.strictEqual(page.browser.at, 0);
  });

  test("with the menu over the form on a phone, every press changes what is in sight", async () => {
    const page = await opened();
    page.sessions.openFromList("a");
    page.openForm();
    page.openMenu();
    page.browser.type("#b");
    page.page.closeSessionMenu();
    await settled();
    assert.strictEqual(page.shows(), "b/items");
    await page.back();
    assert.strictEqual(page.shows(), "a/items");
    assert.strictEqual(page.browser.at, 1);
    await page.back();
    assert.strictEqual(page.shows(), "list");
    assert.strictEqual(page.browser.at, 0);
  });

  test("with the shortcuts over the form that a desk leaves open, every press changes what is in sight", async () => {
    const page = await opened({ arrangement: "desk", hash: "#a" });
    page.openForm();
    page.page.openShortcuts();
    page.browser.type("#b");
    await settled();
    assert.strictEqual(page.shows(), "b/items form");
    await page.back();
    assert.strictEqual(page.shows(), "a/items form");
    assert.strictEqual(page.browser.at, 1);
    await page.back();
    assert.strictEqual(page.shows(), "a/items");
    assert.strictEqual(page.browser.at, 0);
  });

  test("another session beneath two closed things is not skipped", async () => {
    const page = await opened({ arrangement: "desk", hash: "#a" });
    page.openForm();
    page.page.openShortcuts();
    await page.back();
    await page.back();
    page.sessions.openSession("b");
    page.browser.travel(2);
    await settled();
    page.browser.type("#b/control");
    await settled();
    await page.back();
    assert.strictEqual(page.shows(), "a/items");
    assert.strictEqual(page.browser.at, 1);
    assert.deepStrictEqual(page.browser.hashes, [
      "#b",
      "#a",
      "#a",
      "#b/control",
    ]);
    await page.back();
    assert.strictEqual(page.shows(), "b/items");
    assert.strictEqual(page.browser.at, 0);
  });

  test("after a reload with two things open, one press leads to the session's own entry", async () => {
    const before = await opened();
    before.sessions.openFromList("a");
    before.openForm();
    before.openMenu();
    const page = await reloaded(before.browser);
    assert.strictEqual(page.shows(), "a/items");
    await page.back();
    assert.strictEqual(page.shows(), "a/items");
    assert.strictEqual(page.browser.at, 1);
    await page.back();
    assert.strictEqual(page.shows(), "list");
  });

  test("an entry without a position is stayed at", async () => {
    const browser = new BrowserHistory();
    const state = (entry: string[]) => ({ page: "agent-board", entry });
    browser.entries = [
      { hash: "#a", state: state([]) },
      { hash: "#a", state: state(["settings"]) },
      { hash: "#b", state: state([]) },
    ];
    browser.at = 2;
    const page = await opened({ arrangement: "desk", browser });
    await page.back();
    assert.strictEqual(page.shows(), "a/items");
    assert.strictEqual(page.browser.at, 1);
    assert.strictEqual(page.browser.returns, 0);
  });
});

describe("a press while the page is itself on its way to another entry", () => {
  const opensWithAnEntry = async (page: Opened) => {
    const { at, pushes } = page.browser;
    const before = page.shows();
    page.openSettings();
    assert.strictEqual(page.browser.pushes, pushes + 1);
    await page.back();
    /* A browser without `popstate` tells of it no earlier. */
    await page.reading.refresh();
    assert.strictEqual(page.shows(), before);
    assert.strictEqual(page.browser.at, at);
  };

  test("back to an entry made for the same as the one that the page leaves", async () => {
    const page = await opened({
      arrangement: "desk",
      hash: "#a",
      popstate: false,
    });
    page.openSettings();
    page.browser.type("#b");
    await settled();
    page.openSettings();
    page.page.closeSettings();
    await page.back();
    await page.reading.refresh();
    await settled();
    assert.strictEqual(page.shows(), "a/items");
    assert.strictEqual(page.browser.at, 0);
    await opensWithAnEntry(page);
  });

  test("forward to an entry made for the same as the one that the page goes to", async () => {
    const page = await opened({ arrangement: "desk", hash: "#a" });
    page.openSettings();
    page.browser.type("#b");
    await settled();
    page.browser.travel(-1);
    page.browser.travel(1);
    assert.strictEqual(page.shows(), "b/items");
    await settled();
    assert.strictEqual(page.shows(), "a/items");
    assert.strictEqual(page.browser.at, 0);
    assert.deepStrictEqual(page.browser.hashes, ["#a", "#a", "#b"]);
    await opensWithAnEntry(page);
  });

  test("an entry without a position is arrived at by what it was made for", async () => {
    const browser = new BrowserHistory();
    browser.entries = [
      { hash: "#a", state: { page: "agent-board", entry: [] } },
    ];
    const page = await opened({ arrangement: "desk", browser });
    page.openSettings();
    page.page.closeSettings();
    page.sessions.openSession("b");
    await settled();
    assert.strictEqual(page.shows(), "b/items");
    assert.strictEqual(page.browser.at, 0);
    assert.strictEqual(page.browser.location.hash, "#b");
    await opensWithAnEntry(page);
  });
});

describe("forward from another session to something that was closed", () => {
  test("on a desk the page stays there", async () => {
    const page = await opened({ arrangement: "desk", hash: "#a" });
    page.openSettings();
    await page.back();
    page.sessions.openSession("b");
    await page.forward();
    assert.strictEqual(page.shows(), "a/items");
    assert.strictEqual(page.browser.at, 1);
    assert.strictEqual(page.browser.returns, 0);
  });

  test("on a phone a jump over an entry stays where it leads", async () => {
    const page = await opened();
    page.sessions.openFromList("a");
    page.openSettings();
    await page.back();
    await page.back();
    page.sessions.openSession("b");
    page.browser.travel(2);
    await settled();
    assert.strictEqual(page.shows(), "a/items");
    assert.strictEqual(page.browser.at, 2);
    assert.strictEqual(page.browser.returns, 0);
  });
});

test("after a reload what lay over the page is closed, and its place is kept", async () => {
  const before = await opened();
  before.sessions.openFromList("a");
  before.sessions.openSession("a", "control");
  before.openSettings();
  const page = await reloaded(before.browser);
  assert.strictEqual(page.shows(), "a/control");
  assert.strictEqual(page.browser.entries.length, 3);
  page.sessions.leaveSession();
  await settled();
  assert.strictEqual(page.shows(), "list");
  assert.strictEqual(page.browser.at, 0);
});

test("going back from the address of an item lands on no item", async () => {
  const page = await opened({ arrangement: "desk", hash: "#a" });
  const tap = await import("../../src/stores/tap.ts");
  page.browser.type("#b/item/one");
  assert.strictEqual(page.shows(), "b/items");
  assert.notStrictEqual(tap.awaited.value, null);
  page.browser.travel(-1);
  assert.strictEqual(tap.awaited.value, null);
  await settled();
  assert.strictEqual(page.shows(), "a/items");
  assert.strictEqual(page.browser.location.hash, "#a");
});

test.each<Arrangement>(["phone", "desk"])(
  "a typed address of a session that the page does not know yet opens it in %s",
  async (arrangement) => {
    const page = await opened({ arrangement, hash: "#a" });
    page.list(["a", "b", "new"]);
    page.browser.type("#new");
    await settled();
    assert.strictEqual(page.shows(), "new/items");
    assert.strictEqual(page.browser.location.hash, "#new");
  },
);
