import assert from "node:assert";
import { afterEach, beforeEach, test, vi } from "vitest";

beforeEach(() => vi.resetModules());
afterEach(() => {
  vi.unstubAllGlobals();
  vi.doUnmock("../../src/page.tsx");
  vi.doUnmock("../../src/open-session.ts");
  vi.doUnmock("../../src/cursor.ts");
  vi.doUnmock("../../src/components/open-on-phone.tsx");
});

/* The module on a page that has read its board, with sessions `a`, `b` and `c`, of which `b` is
   selected. `taken` are the keys that the Overview takes. */
async function loaded({ taken = [] as string[] } = {}) {
  const log: string[] = [];
  const doing = (what: string) => () => void log.push(what);
  class Element {
    constructor(readonly inside = "") {}
    closest(selector: string) {
      return this.inside && selector.includes(this.inside) ? this : null;
    }
  }
  let offer: (event: object) => void = () => {};
  vi.stubGlobal("Element", Element);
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
    closeSessionsPage: doing("sessions page closed"),
    closeStartForm: doing("form closed"),
    isInStartForm: (element: Element | null) => element?.inside === "form",
    barHasFocus: () => false,
  }));
  vi.doMock("../../src/open-session.ts", () => ({
    openSession: (sid: string) => void log.push("open " + sid),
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
  const Selection = await import("../../src/stores/selection.ts");
  const Form = await import("../../src/stores/start-form.ts");
  Board.phase.value = "ready";
  Board.sessions.value = ["a", "b", "c"].map((id) => ({
    id,
    needsYou: 0,
    live: true,
    controllable: false,
    items: [],
  }));
  Selection.sid.value = "b";
  followKeys();

  /* What a key does, and whether the browser is kept from its own. */
  function press(
    key: string,
    given: { inside?: string } & Partial<KeyboardEvent> = {},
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
  return { press, leaveSettings, log, Address, Board, Layout, Selection, Form };
}

test("Escape closes one thing at a time, from the menu down to the start form", async () => {
  const { press, Address, Layout, Form } = await loaded();
  Layout.menuOpen.value = true;
  Layout.settingsOpen.value = true;
  Layout.pageOpen.value = true;
  Address.phoneOpen.value = true;
  Form.start.value = { ...Form.start.value, form: "shown" };

  assert.deepStrictEqual(press("Escape"), ["menu closed", "prevented"]);
  Layout.menuOpen.value = false;
  assert.deepStrictEqual(press("Escape"), ["phone panel closed", "prevented"]);
  Address.phoneOpen.value = false;
  assert.deepStrictEqual(press("Escape"), ["settings closed", "prevented"]);
  Layout.settingsOpen.value = false;
  assert.deepStrictEqual(press("Escape"), [
    "sessions page closed",
    "prevented",
  ]);
  Layout.pageOpen.value = false;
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

test("leaving the settings without a key closes the phone panel first, then the settings", async () => {
  const { leaveSettings, log, Address, Layout } = await loaded();
  Layout.settingsOpen.value = true;
  Layout.pageOpen.value = true;
  Address.phoneOpen.value = true;
  leaveSettings();
  assert.deepStrictEqual(log, ["phone panel closed"]);
  Address.phoneOpen.value = false;
  leaveSettings();
  assert.deepStrictEqual(log, ["phone panel closed", "settings closed"]);
});

test("every key but Escape is left to the settings and to the session's menu while they are open", async () => {
  const { press, Layout } = await loaded({ taken: ["j", "k", " ", "Enter"] });
  for (const open of [Layout.settingsOpen, Layout.menuOpen]) {
    open.value = true;
    for (const key of ["j", "k", "h", "l", " ", "Enter", "/"])
      assert.deepStrictEqual(press(key), []);
    open.value = false;
  }
});

test("no single key acts under the sessions page, in the Control view, in the form, with a modifier or before the board", async () => {
  const { press, Board, Layout } = await loaded();
  Layout.pageOpen.value = true;
  assert.deepStrictEqual(press("l"), []);
  Layout.pageOpen.value = false;
  for (const inside of ["#control", "form"])
    assert.deepStrictEqual(press("l", { inside }), []);
  for (const modifier of ["ctrlKey", "metaKey", "altKey"])
    assert.deepStrictEqual(press("l", { [modifier]: true }), []);
  Board.phase.value = "loading";
  assert.deepStrictEqual(press("l"), []);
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
