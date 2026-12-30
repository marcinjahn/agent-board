import assert from "node:assert";
import { afterEach, beforeEach, test, vi } from "vitest";

beforeEach(() => vi.resetModules());
afterEach(() => vi.unstubAllGlobals());

/* Copying by selection, on a page without the clipboard API. `copiedIn` is where the field stood
   when the browser was told to copy. */
async function loaded() {
  const copiedIn: string[] = [];
  const focused: string[] = [];
  let holder = "";

  class Element {
    name: string;
    constructor(name: string) {
      this.name = name;
    }
    focus() {
      focused.push(this.name);
    }
    append() {
      holder = this.name;
    }
  }
  const field = {
    setAttribute() {},
    select() {},
    setSelectionRange() {},
    remove() {
      holder = "";
    },
  };
  vi.stubGlobal("HTMLElement", Element);
  vi.stubGlobal("SVGElement", class {});
  vi.stubGlobal("navigator", {});
  vi.stubGlobal("document", {
    activeElement: new Element("button"),
    body: new Element("body"),
    createElement: () => field,
    execCommand: () => {
      copiedIn.push(holder);
      return true;
    },
  });
  const { copyText } = await import("../../src/clipboard.ts");
  const { noteModalOpened } = await import("../../src/modal-stack.ts");

  class Dialog extends Element {
    open = false;
    isConnected = true;
    show() {
      this.open = true;
      noteModalOpened(this as unknown as HTMLDialogElement);
    }
  }
  const dialog = (name: string) => new Dialog(name);
  /* Where the field of this copy stood. */
  async function copy() {
    await copyText("made up");
    assert.strictEqual(holder, "", "the field was taken away");
    assert.strictEqual(focused.at(-1), "button");
    return copiedIn.at(-1);
  }
  return { dialog, copy };
}

test("the field goes into the body while no modal dialog is open", async () => {
  const { dialog, copy } = await loaded();
  assert.strictEqual(await copy(), "body");
  const closed = dialog("closed");
  closed.show();
  closed.open = false;
  assert.strictEqual(await copy(), "body");
});

test("the field goes into the modal dialog that was opened last", async () => {
  const { dialog, copy } = await loaded();
  const first = dialog("first");
  const second = dialog("second");
  second.show();
  first.show();
  assert.strictEqual(await copy(), "first");

  second.open = false;
  second.show();
  assert.strictEqual(await copy(), "second");

  second.open = false;
  assert.strictEqual(await copy(), "first");
});
