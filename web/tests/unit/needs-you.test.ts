import assert from "node:assert";
import { afterEach, beforeEach, test, vi } from "vitest";

beforeEach(() => vi.resetModules());
afterEach(() => vi.unstubAllGlobals());

/* The module in a window that notes each title and icon it is given. */
async function loaded() {
  const icons: (string | undefined)[] = [];
  const titles: string[] = [];
  vi.stubGlobal("document", {
    set title(title: string) {
      titles.push(title);
    },
    createElement: () => {
      const attributes = new Map<string, string>();
      return {
        attributes,
        setAttribute: (name: string, value: string) =>
          attributes.set(name, value),
      };
    },
    querySelector: () => ({
      replaceWith: (icon: { attributes: Map<string, string> }) =>
        icons.push(icon.attributes.get("href")),
    }),
  });
  const { nameWindow, showNeedsYouCount } =
    await import("../../src/needs-you.ts");
  return { nameWindow, showNeedsYouCount, icons, titles };
}

test("the title follows the count, and the icon whether there is one", async () => {
  const { showNeedsYouCount, icons, titles } = await loaded();
  for (const count of [0, 2, 2, 3, 0, 0]) showNeedsYouCount(count);
  assert.deepStrictEqual(titles, [
    "(2) agent-board",
    "(3) agent-board",
    "agent-board",
  ]);
  assert.deepStrictEqual(icons, ["favicon-badge.svg", "favicon.svg"]);
});

test("the title names the session on screen before the board, and is written only on a change", async () => {
  const { nameWindow, showNeedsYouCount, icons, titles } = await loaded();
  nameWindow(null);
  nameWindow("Loan calculator");
  nameWindow("Loan calculator");
  showNeedsYouCount(1);
  nameWindow("Book index");
  nameWindow(null);
  assert.deepStrictEqual(titles, [
    "Loan calculator - agent-board",
    "(1) Loan calculator - agent-board",
    "(1) Book index - agent-board",
    "(1) agent-board",
  ]);
  assert.deepStrictEqual(icons, ["favicon-badge.svg"]);
});
