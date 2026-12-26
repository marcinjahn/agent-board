import assert from "node:assert";
import { afterEach, test, vi } from "vitest";

import { showNeedsYouCount } from "../../src/needs-you.ts";

afterEach(() => vi.unstubAllGlobals());

test("the title and the icon change only with the count", () => {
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
        setAttribute: (name: string, value: string) => attributes.set(name, value),
      };
    },
    querySelector: () => ({
      replaceWith: (icon: { attributes: Map<string, string> }) =>
        icons.push(icon.attributes.get("href")),
    }),
  });

  for (const count of [0, 2, 2, 3, 0, 0]) showNeedsYouCount(count);

  assert.deepStrictEqual(titles, ["(2) agent-board", "(3) agent-board", "agent-board"]);
  assert.deepStrictEqual(icons, ["favicon-badge.svg", "favicon-badge.svg", "favicon.svg"]);
});
