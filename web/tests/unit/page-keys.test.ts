import assert from "node:assert";
import { afterEach, beforeAll, beforeEach, test, vi } from "vitest";

beforeEach(() => vi.resetModules());
afterEach(() => {
  vi.unstubAllGlobals();
  vi.doUnmock("../../src/page.tsx");
  vi.doUnmock("../../src/open-session.ts");
  vi.doUnmock("../../src/opened-row.ts");
  vi.doUnmock("../../src/pane-scroll.ts");
  vi.doUnmock("../../src/control-opening.ts");
  vi.doUnmock("../../src/cursor.ts");
  vi.doUnmock("../../src/components/open-on-phone.tsx");
  vi.doUnmock("../../src/layout.ts");
  vi.doUnmock("../../src/message-opening.ts");
});

/* The module on a page that has read its board, with sessions `a`, `b` and `c`, of which `b` is
   selected. `taken` are the keys that the Overview takes, and `messageBoxOpen` tells of the box that
   the message button opens on a phone. */
async function loaded({ taken = [] as string[], messageBoxOpen = false } = {}) {
  const log: string[] = [];
  const doing = (what: string) => () => void log.push(what);
  class Element {
    constructor(readonly inside = "") {}
    closest(selector: string) {
      return this.inside && selector.includes(this.inside) ? this : null;
    }
  }
  let offer: (event: object) => void = () => {};
  class HTMLInputElement extends Element {
    type = "text";
  }
  class HTMLTextAreaElement extends Element {}
  class HTMLSelectElement extends Element {}
  vi.stubGlobal("Element", Element);
  vi.stubGlobal("HTMLInputElement", HTMLInputElement);
  vi.stubGlobal("HTMLTextAreaElement", HTMLTextAreaElement);
  vi.stubGlobal("HTMLSelectElement", HTMLSelectElement);
  vi.stubGlobal("document", {
    addEventListener: (_type: string, listener: typeof offer) =>
      (offer = listener),
  });
  vi.doMock("../../src/components/open-on-phone.tsx", () => ({
    closePhonePanel: doing("phone panel closed"),
  }));
  vi.doMock("../../src/page.tsx", () => ({
    closeSessionMenu: doing("menu closed"),
    closeSettings: doing("settings closed"),
    closeShortcuts: doing("shortcuts closed"),
    closeUsage: doing("usage view closed"),
    closeStartForm: doing("form closed"),
    openShortcuts: doing("shortcuts"),
    showStartForm: doing("form"),
    isInStartForm: (element: Element | null) => element?.inside === "form",
    barHasFocus: () => false,
  }));
  vi.doMock("../../src/layout.ts", () => ({
    closeSessions: (closed: boolean) =>
      void log.push("sessions " + (closed ? "closed" : "opened")),
    closeControlView: (closed: boolean) =>
      void log.push("control " + (closed ? "closed" : "opened")),
  }));
  vi.doMock("../../src/pane-scroll.ts", () => ({
    scrollPaneByKey: ({ key, ctrlKey, metaKey }: KeyboardEvent) => {
      if (ctrlKey || metaKey) log.push("pane " + key);
    },
  }));
  vi.doMock("../../src/control-opening.ts", () => ({
    focusBesideTerminal: doing("terminal"),
  }));
  vi.doMock("../../src/message-opening.ts", () => ({
    openedBox: () =>
      messageBoxOpen
        ? { contains: ({ inside }: Element) => inside === "message box" }
        : null,
    closeMessageBox: (focus: string) =>
      void log.push("message box closed, focus: " + focus),
  }));
  vi.doMock("../../src/open-session.ts", () => ({
    openSession: (sid: string, place?: string) =>
      void log.push(["open", sid, place].filter(Boolean).join(" ")),
  }));
  vi.doMock("../../src/opened-row.ts", () => ({
    leaveOpenedRow: doing("row left"),
  }));
  vi.doMock("../../src/cursor.ts", () => ({
    takeOverviewKey: ({ key }: KeyboardEvent) => {
      log.push("offered " + key);
      return taken.includes(key);
    },
  }));
  const { followKeys, leaveSettings } = await import("../../src/page-keys.ts");
  const Address = await import("../../src/stores/addresses.ts");
  const Board = await import("../../src/stores/board.ts");
  const Layout = await import("../../src/stores/layout.ts");
  const Opened = await import("../../src/stores/opened.ts");
  const Selection = await import("../../src/stores/selection.ts");
  const Form = await import("../../src/stores/start-form.ts");
  Board.phase.value = "ready";
  Board.sessions.value = ["a", "b", "c"].map((id) => ({
    id,
    needsYou: 0,
    live: true,
    controllable: true,
    items: [],
  }));
  Selection.sid.value = "b";
  followKeys();

  /* What a key does, and whether the browser is kept from its own. */
  function press(
    key: string,
    given: { inside?: string; target?: object } & Partial<
      Omit<KeyboardEvent, "target">
    > = {},
  ) {
    const { inside, ...more } = given;
    log.length = 0;
    let prevented = false;
    offer({
      key,
      target: new Element(inside),
      preventDefault: () => (prevented = true),
      ...more,
    });
    return [...log, ...(prevented ? ["prevented"] : [])];
  }
  const fieldsIn = (inside?: string) => [
    new HTMLInputElement(inside),
    new HTMLTextAreaElement(inside),
    new HTMLSelectElement(inside),
  ];
  return {
    press,
    fieldsIn,
    leaveSettings,
    log,
    Address,
    Board,
    Layout,
    Opened,
    Selection,
    Form,
  };
}

/* The first load of the modules is many times slower than the later ones, and on a loaded machine
   can outlast the limit of a case. A case ended while it loads still runs on, and writes into the
   stores that the next case reads. */
beforeAll(async () => {
  await loaded();
}, 30_000);

const OPENED = {
  sid: "b",
  kind: "item",
  key: "b/one",
  hasEntry: true,
} as const;

test("Escape closes one thing at a time, from the menu down to the start form", async () => {
  const { press, Address, Layout, Form } = await loaded();
  Layout.menuOpen.value = true;
  Layout.settingsOpen.value = true;
  Address.phoneOpen.value = true;
  Form.start.value = { ...Form.start.value, form: "shown" };

  assert.deepStrictEqual(press("Escape"), ["menu closed", "prevented"]);
  Layout.menuOpen.value = false;
  assert.deepStrictEqual(press("Escape"), ["phone panel closed", "prevented"]);
  Address.phoneOpen.value = false;
  assert.deepStrictEqual(press("Escape"), ["settings closed", "prevented"]);
  Layout.settingsOpen.value = false;
  assert.deepStrictEqual(press("Escape", { inside: "form" }), [
    "form closed",
    "prevented",
  ]);
  assert.deepStrictEqual(press("Escape", { defaultPrevented: true }), []);
});

test("Escape in the Control view is left to it, and elsewhere closes the start form", async () => {
  const { press, Form } = await loaded();
  Form.start.value = { ...Form.start.value, form: "shown" };
  assert.deepStrictEqual(press("Escape", { inside: "#control" }), []);
  assert.deepStrictEqual(press("Escape"), ["form closed", "prevented"]);
});

test("Escape inside the opened message box closes it, but not while a character is composed", async () => {
  const { press } = await loaded({ messageBoxOpen: true });
  const inside = "message box";
  assert.deepStrictEqual(press("Escape", { inside }), [
    "message box closed, focus: button",
    "prevented",
  ]);
  assert.ok(
    !press("Escape", { inside, isComposing: true }).includes("prevented"),
  );
  assert.ok(!press("Escape").includes("prevented"));
});

test("leaving the settings without a key closes the phone panel first, then the settings", async () => {
  const { leaveSettings, log, Address, Layout } = await loaded();
  Layout.settingsOpen.value = true;
  Address.phoneOpen.value = true;
  leaveSettings();
  assert.deepStrictEqual(log, ["phone panel closed"]);
  Address.phoneOpen.value = false;
  leaveSettings();
  assert.deepStrictEqual(log, ["phone panel closed", "settings closed"]);
});

test("every key but Escape is left to the settings, the usage view, the shortcuts and the session's menu while they are open", async () => {
  const { press, Layout } = await loaded({ taken: ["j", "k", " ", "Enter"] });
  for (const open of [
    Layout.settingsOpen,
    Layout.usageOpen,
    Layout.shortcutsOpen,
    Layout.menuOpen,
  ]) {
    open.value = true;
    for (const key of ["j", "k", "h", "l", " ", "Enter", "/", "1", "n", "?"])
      assert.deepStrictEqual(press(key), []);
    open.value = false;
  }
});

test("behind a row that is open by itself no key acts, and Escape goes one step out of its sheet", async () => {
  const { press, fieldsIn, Opened, Form } = await loaded({
    taken: ["j", "k", " ", "Enter"],
  });
  Opened.opened.value = OPENED;
  Form.start.value = { ...Form.start.value, form: "shown" };
  for (const target of [undefined, ...fieldsIn()]) {
    const given = target ? { target } : {};
    for (const key of ["j", "k", "h", "l", " ", "Enter", "/", "1", "n", "?"])
      assert.deepStrictEqual(press(key, given), []);
    assert.deepStrictEqual(press("Home", { ...given, ctrlKey: true }), []);
    assert.deepStrictEqual(press("Escape", given), ["row left", "prevented"]);
  }
});

test("a held Space presses nothing in a row that is open by itself, and is typed in its field", async () => {
  const { press, fieldsIn, Opened } = await loaded();
  Opened.opened.value = OPENED;
  const [, textField] = fieldsIn();
  assert.deepStrictEqual(press(" ", { repeat: true }), ["prevented"]);
  assert.deepStrictEqual(press(" ", { repeat: true, target: textField }), []);
});

test("Escape closes the settings before the row that is open beneath them", async () => {
  const { press, Layout, Opened } = await loaded();
  Opened.opened.value = OPENED;
  Layout.settingsOpen.value = true;
  assert.deepStrictEqual(press("Escape"), ["settings closed", "prevented"]);
});

test("no single key acts while the sessions list is the page, in the Control view but for the keys of the panes, in the form, with a modifier or before the board", async () => {
  const { press, Board, Layout, Selection } = await loaded();
  Layout.arrangement.value = "phone";
  Selection.sid.value = null;
  assert.deepStrictEqual(press("l"), []);
  Selection.sid.value = "b";
  for (const inside of ["#control", "form"])
    assert.deepStrictEqual(press("l", { inside }), []);
  for (const modifier of ["ctrlKey", "metaKey", "altKey"])
    assert.deepStrictEqual(press("l", { [modifier]: true }), []);
  Board.phase.value = "loading";
  assert.deepStrictEqual(press("l"), []);
});

test("Escape closes the view of usage and of this PC before the row that is open beneath it", async () => {
  const { press, Layout, Opened } = await loaded();
  Opened.opened.value = OPENED;
  Layout.usageOpen.value = true;
  assert.deepStrictEqual(press("Escape"), ["usage view closed", "prevented"]);
});

test("Escape closes the keyboard shortcuts", async () => {
  const { press, Layout } = await loaded();
  Layout.shortcutsOpen.value = true;
  assert.deepStrictEqual(press("Escape"), ["shortcuts closed", "prevented"]);
});

test("1 and 3 go to the items and the terminal of the session, and 2 does nothing without an initiative", async () => {
  const { press } = await loaded();
  assert.deepStrictEqual(press("1"), [
    "offered 1",
    "open b items",
    "prevented",
  ]);
  assert.deepStrictEqual(press("2"), ["offered 2"]);
  assert.deepStrictEqual(press("3"), [
    "offered 3",
    "open b control",
    "prevented",
  ]);
});

test("beside the Overview 3 gives the keyboard to the terminal, open or closed", async () => {
  const { press, Layout } = await loaded();
  for (const rail of [false, true]) {
    Layout.shown.value = {
      overview: true,
      control: !rail,
      controlRail: rail,
      sessionsRail: false,
    };
    assert.deepStrictEqual(press("3"), ["offered 3", "terminal", "prevented"]);
  }
});

test("n opens the start form, also from the sessions list, and ? the shortcuts where there is more than one pane", async () => {
  const { press, Layout, Selection } = await loaded();
  Layout.arrangement.value = "phone";
  assert.deepStrictEqual(press("?"), ["offered ?"]);
  Layout.arrangement.value = "desk";
  assert.deepStrictEqual(press("?", { shiftKey: true }), [
    "offered ?",
    "shortcuts",
    "prevented",
  ]);
  Layout.arrangement.value = "phone";
  Selection.sid.value = null;
  assert.deepStrictEqual(press("n"), ["form", "prevented"]);
});

test("[ and ] close and open the sessions and the Control view where the panes stand side by side", async () => {
  const { press, Layout } = await loaded();
  Layout.arrangement.value = "desk";
  for (const closed of [false, true]) {
    Layout.shown.value = {
      overview: true,
      control: !closed,
      controlRail: closed,
      sessionsRail: closed,
    };
    const done = closed ? "opened" : "closed";
    assert.deepStrictEqual(press("["), [
      "offered [",
      "sessions " + done,
      "prevented",
    ]);
    assert.deepStrictEqual(press("]"), [
      "offered ]",
      "control " + done,
      "prevented",
    ]);
  }
  Layout.shown.value = {
    overview: true,
    control: false,
    controlRail: false,
    sessionsRail: false,
  };
  assert.deepStrictEqual(press("]"), ["offered ]"]);
  Layout.arrangement.value = "phone";
  assert.deepStrictEqual(press("["), ["offered ["]);
});

test("in the Control view [ and ] act where they do elsewhere, but not in a field or with a modifier", async () => {
  const { press, fieldsIn, Layout } = await loaded();
  const inside = "#control";
  const both = (given: object) => [press("[", given), press("]", given)];
  Layout.arrangement.value = "desk";
  Layout.shown.value = {
    overview: true,
    control: true,
    controlRail: false,
    sessionsRail: false,
  };
  assert.deepStrictEqual(both({ inside }), [
    ["sessions closed", "prevented"],
    ["control closed", "prevented"],
  ]);
  for (const target of fieldsIn(inside))
    assert.deepStrictEqual(both({ target }), [[], []]);
  for (const modifier of ["ctrlKey", "metaKey", "altKey"])
    assert.deepStrictEqual(both({ inside, [modifier]: true }), [[], []]);
  Layout.shown.value = { ...Layout.shown.value, control: false };
  assert.deepStrictEqual(press("]", { inside }), []);
  Layout.arrangement.value = "phone";
  assert.deepStrictEqual(both({ inside }), [[], []]);
});

test("a field keeps the characters typed in it", async () => {
  const { press, fieldsIn, Layout } = await loaded();
  Layout.arrangement.value = "desk";
  for (const target of fieldsIn())
    for (const key of ["1", "3", "n", "?", "[", "]"])
      assert.deepStrictEqual(press(key, { target }), ["offered " + key]);
});

test("the chords for the ends of a document reach the pane, and no other chord does", async () => {
  const { press } = await loaded();
  assert.deepStrictEqual(press("Home", { ctrlKey: true }), ["pane Home"]);
  assert.deepStrictEqual(press("ArrowDown", { metaKey: true }), [
    "pane ArrowDown",
  ]);
  assert.deepStrictEqual(press("PageDown", { ctrlKey: true }), []);
  assert.deepStrictEqual(press("1", { ctrlKey: true }), []);
});

test("h, l and the arrows step round the sessions unless the Overview takes the key", async () => {
  const { press, Selection } = await loaded({ taken: ["ArrowRight"] });
  assert.deepStrictEqual(press("h"), ["offered h", "open a", "prevented"]);
  assert.deepStrictEqual(press("ArrowLeft"), [
    "offered ArrowLeft",
    "open a",
    "prevented",
  ]);
  assert.deepStrictEqual(press("ArrowRight"), ["offered ArrowRight"]);
  Selection.sid.value = "c";
  assert.deepStrictEqual(press("l"), ["offered l", "open a", "prevented"]);
});
