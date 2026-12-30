import assert from "node:assert";
import { afterEach, beforeEach, test, vi } from "vitest";

import type { Item } from "../../src/payloads.ts";
import { itemKey } from "../../src/rules/session-follow.ts";

const MOCKED = [
  "../../src/board-changes.ts",
  "../../src/components/items-frame.tsx",
  "../../src/control-opening.ts",
  "../../src/folds.ts",
  "../../src/opened-row.ts",
  "../../src/place.ts",
  "../../src/redraw.ts",
];

beforeEach(() => vi.resetModules());
afterEach(() => {
  vi.unstubAllGlobals();
  for (const module of MOCKED) vi.doUnmock(module);
});

const SID = "a";

/* The keys on the rows of a session with these items, which are drawn nowhere. `messageBox` is
   whether a message box is in sight. */
async function loaded(
  items: Item[],
  mirroredItems: object[] = [],
  { messageBox = false } = {},
) {
  const log: string[] = [];
  class Element {
    dataset: { item: string } | { step: string };
    constructor(
      readonly id: string,
      step: boolean,
    ) {
      this.dataset = step ? { step: id } : { item: id };
    }
    closest() {
      return this;
    }
    matches() {
      return false;
    }
    querySelector() {
      return null;
    }
    getAttribute(name: string) {
      return name === "data-session" ? SID : this.id;
    }
  }
  class HTMLButtonElement extends Element {}
  /* A field that stands in no row. */
  class Field extends Element {
    constructor() {
      super("", false);
    }
    override closest() {
      return null as never;
    }
    blur() {
      log.push("blurred");
    }
  }
  class HTMLTextAreaElement extends Field {}
  class HTMLSelectElement extends Field {}
  vi.stubGlobal("Element", Element);
  vi.stubGlobal("HTMLButtonElement", HTMLButtonElement);
  vi.stubGlobal("HTMLInputElement", class {});
  vi.stubGlobal("HTMLTextAreaElement", HTMLTextAreaElement);
  vi.stubGlobal("HTMLSelectElement", HTMLSelectElement);
  vi.stubGlobal("window", {
    localStorage: { getItem: () => null, setItem() {}, removeItem() {} },
    addEventListener: () => {},
  });
  vi.doMock("../../src/board-changes.ts", () => ({
    tickAction: ({ id }: { id: string }, done: boolean) =>
      void log.push(`tick ${id} ${done}`),
  }));
  vi.doMock("../../src/components/items-frame.tsx", () => ({
    searchInput: () => null,
  }));
  vi.doMock("../../src/control-opening.ts", () => ({
    focusBesideTerminal: () => false,
    focusMessageBox: () => {
      if (messageBox) log.push("message box");
      return messageBox;
    },
    openControlOf: (sid: string) => void log.push(`control of ${sid}`),
  }));
  vi.doMock("../../src/folds.ts", () => ({
    changeFold: (_sid: string, _view: object, key: string, open: boolean) =>
      void log.push(`fold ${key} ${open}`),
  }));
  vi.doMock("../../src/opened-row.ts", () => ({
    openRow: (
      { key }: { key: string },
      { by, focus }: { by: string; focus?: string },
    ) => log.push(`open ${key} by ${by} at ${focus}`) > 0,
  }));
  vi.doMock("../../src/place.ts", () => ({ openRows: () => [] }));
  vi.doMock("../../src/redraw.ts", () => ({ redraw: () => {} }));

  const { takeOverviewKey } = await import("../../src/cursor.ts");
  const Drawing = await import("../../src/stores/drawing.ts");
  const Selection = await import("../../src/stores/selection.ts");
  const { readLists } = await import("../../src/overview-lists.ts");
  Selection.items.value = items;
  Selection.finishedOpen.value = ["finished-items"];
  Drawing.lists.value = readLists(
    { id: SID, live: true, controllable: true, items, mirroredItems } as never,
    null,
  );

  /* What the page does on a key, and whether the browser's own press of the row is kept. */
  function press(
    key: string,
    id: string,
    { repeat = false, ownRow = true, step = false } = {},
  ) {
    log.length = 0;
    let prevented = false;
    const target = ownRow
      ? new HTMLButtonElement(id, step)
      : new Element(id, step);
    const taken = takeOverviewKey({
      key,
      repeat,
      target,
      preventDefault: () => (prevented = true),
    } as never);
    return { did: [...log], pressed: !taken && !prevented };
  }

  /* The same in a field, and whether the field still gets the key. */
  function type(key: string, field: "text" | "choice") {
    log.length = 0;
    let prevented = false;
    const taken = takeOverviewKey({
      key,
      repeat: false,
      target:
        field === "text" ? new HTMLTextAreaElement() : new HTMLSelectElement(),
      preventDefault: () => (prevented = true),
    } as never);
    return { did: [...log], taken, typed: !prevented };
  }
  return { press, type };
}

const item = (kind: string, more: Partial<Item> = {}): Item => ({
  id: "one",
  kind,
  status: "open",
  title: "One",
  ...more,
});
const KEY = itemKey(SID, "one");

test("Space marks an action as done on its row", async () => {
  const { press } = await loaded([item("action")]);
  assert.deepStrictEqual(press(" ", "one"), {
    did: ["tick one true"],
    pressed: false,
  });
});

test("Space opens a decision at its first choice, or at the field where there is none", async () => {
  const options = [{ label: "Yes" }, { label: "No" }];
  const choosing = await loaded([item("decision", { options })]);
  assert.deepStrictEqual(choosing.press(" ", "one"), {
    did: [`open ${KEY} by press at opt-one-0`],
    pressed: false,
  });
  vi.resetModules();
  const typing = await loaded([item("decision")]);
  assert.deepStrictEqual(typing.press(" ", "one"), {
    did: [`open ${KEY} by press at ans-one`],
    pressed: false,
  });
});

test("Space on a dialog leads to the Control view", async () => {
  const { press } = await loaded(
    [],
    [{ id: "one", kind: "question", questions: [{ question: "Which one?" }] }],
  );
  assert.deepStrictEqual(press(" ", "one"), {
    did: [`control of ${SID}`],
    pressed: false,
  });
});

test("Space presses the row where there is nothing to answer or tick, and Enter presses any", async () => {
  for (const other of [
    item("report"),
    item("waiting"),
    item("action", { user: { done: true, at: "2026-01-01T12:00:00Z" } }),
    item("decision", { status: "done" }),
  ]) {
    const { press } = await loaded([other]);
    assert.deepStrictEqual(press(" ", "one"), { did: [], pressed: true });
    assert.deepStrictEqual(press("Enter", "one"), { did: [], pressed: true });
    vi.resetModules();
  }
  const { press } = await loaded([item("action")]);
  assert.deepStrictEqual(press("Enter", "one"), { did: [], pressed: true });
});

test("a held Space does nothing more, on this row or the next", async () => {
  const { press } = await loaded([item("action")]);
  assert.deepStrictEqual(press(" ", "one", { repeat: true }), {
    did: [],
    pressed: false,
  });
});

test("Space shows or hides the tasks of a phase, and does nothing on a step without any", async () => {
  const { press } = await loaded([]);
  const { lists } = await import("../../src/stores/drawing.ts");
  const step = (key: string, foldable: boolean, open: boolean) => ({
    key: `plan/${key}`,
    row: { key, group: "work", foldable, open },
  });
  lists.value = {
    sid: SID,
    initiative: {
      rows: [
        step("phase/1", true, true),
        step("phase/1/task/1", false, false),
        step("phase/2", true, false),
        step("phase/3", false, false),
      ],
    },
  } as never;

  for (const [key, did] of [
    ["phase/1", ["fold phase/1 false"]],
    ["phase/1/task/1", []],
    ["phase/2", ["fold phase/2 true"]],
    ["phase/3", []],
  ] as [string, string[]][])
    assert.deepStrictEqual(press(" ", `plan/${key}`, { step: true }), {
      did,
      pressed: false,
    });
});

test("Enter presses the row of a phase", async () => {
  const { press } = await loaded([]);
  assert.deepStrictEqual(press("Enter", "plan/phase/1", { step: true }), {
    did: [],
    pressed: true,
  });
});

test("a text area and a select keep every key, and Escape leaves them", async () => {
  const { type } = await loaded([item("action")], [], { messageBox: true });
  for (const field of ["text", "choice"] as const) {
    for (const key of ["j", "k", "m", "i", "/", " ", "ArrowDown", "Enter"])
      assert.deepStrictEqual(
        type(key, field),
        { did: [], taken: true, typed: true },
        `"${key}" in the ${field}`,
      );
    assert.deepStrictEqual(type("Escape", field).did, ["blurred"]);
  }
});

test("m goes to the message box where one is in sight", async () => {
  const boxed = await loaded([item("action")], [], { messageBox: true });
  assert.deepStrictEqual(boxed.press("m", "one"), {
    did: ["message box"],
    pressed: false,
  });
  vi.resetModules();
  const without = await loaded([item("action")]);
  assert.deepStrictEqual(without.press("m", "one"), { did: [], pressed: true });
});

test("Space on a row of a custom view is left to the browser", async () => {
  const { press } = await loaded([item("action")]);
  assert.deepStrictEqual(press(" ", "one", { ownRow: false }), {
    did: [],
    pressed: true,
  });
});
