import assert from "node:assert";
import fs from "node:fs";
import { afterEach, beforeEach, describe, test, vi } from "vitest";

import {
  readCorners,
  readTheme,
  shownScheme,
} from "../../src/rules/appearance.ts";
import { inlineScripts, PAGE } from "./page-files.js";

/* A page of which the test sees the attributes of <html> and the colours of the bars. */
function standIn(stored: Record<string, string> = {}) {
  const attributes = new Map<string, string>();
  const bars = [
    { media: "(prefers-color-scheme: light)", content: "light ground" },
    { media: "(prefers-color-scheme: dark)", content: "dark ground" },
  ];
  const document = {
    documentElement: {
      setAttribute: (name: string, value: string) =>
        attributes.set(name, value),
      removeAttribute: (name: string) => attributes.delete(name),
    },
    querySelectorAll: () => bars,
  };
  const entries = new Map(Object.entries(stored));
  const localStorage = {
    getItem: (key: string) => entries.get(key) ?? null,
    setItem: (key: string, value: string) => entries.set(key, value),
    removeItem: (key: string) => entries.delete(key),
  };
  return {
    document,
    localStorage,
    /* What is stored of the look: the page keeps other entries there too. */
    stored: () =>
      Object.fromEntries(
        [...entries].filter(([key]) => /\.(theme|corners)$/.test(key)),
      ),
    attributes: () => Object.fromEntries(attributes),
    bars: () => bars.map(({ content }) => content),
  };
}

test.each([
  ["system", null, null],
  ["system", "dark", "dark"],
  ["system", "light", "light"],
  ["dark", null, "dark"],
  ["dark", "light", "dark"],
  ["light", null, "light"],
  ["light", "dark", "light"],
] as const)(
  "the theme %s with %s held shows the scheme %s",
  (theme, held, shown) => {
    assert.strictEqual(shownScheme(theme, held), shown);
  },
);

test.each([null, "", "system", "Dark", "solarized"])(
  "the stored theme %j is the system's",
  (stored) => {
    assert.strictEqual(readTheme(stored), "system");
  },
);

test.each([null, "", "soft", "Square", "round"])(
  "the stored corners %j are soft",
  (stored) => {
    assert.strictEqual(readCorners(stored), "soft");
  },
);

const STORED = [
  undefined,
  "",
  "system",
  "dark",
  "light",
  "soft",
  "square",
  "x",
];

describe("the script of index.html", () => {
  const [script] = inlineScripts(fs.readFileSync(PAGE, "utf8"));
  const run = new Function("document", "localStorage", script);

  test.each(
    STORED.flatMap((theme) => STORED.map((corners) => ({ theme, corners }))),
  )(
    "sets what the rule says for the theme $theme and the corners $corners",
    ({ theme, corners }) => {
      const page = standIn({
        ...(theme !== undefined && { "agent-board.theme": theme }),
        ...(corners !== undefined && { "agent-board.corners": corners }),
      });

      run(page.document, page.localStorage);

      const scheme = shownScheme(readTheme(theme ?? null), null);
      assert.deepStrictEqual(page.attributes(), {
        ...(scheme && { "data-theme": scheme }),
        "data-corners": readCorners(corners ?? null),
      });
    },
  );

  test("leaves the defaults where the browser refuses storage", () => {
    const page = standIn();

    run(page.document, {
      getItem() {
        throw new Error("refused");
      },
    });

    assert.deepStrictEqual(page.attributes(), { "data-corners": "soft" });
  });
});

describe("a choice", () => {
  let page: ReturnType<typeof standIn>;

  beforeEach(() => vi.resetModules());
  afterEach(() => vi.unstubAllGlobals());

  async function opened(stored: Record<string, string> = {}) {
    page = standIn(stored);
    vi.stubGlobal("document", page.document);
    vi.stubGlobal("window", { localStorage: page.localStorage });
    const appearance = await import("../../src/appearance.ts");
    appearance.applyAppearance();
    return appearance;
  }

  test("of a theme shows at once, on both bars too, and is remembered", async () => {
    const { chooseTheme } = await opened();

    chooseTheme("dark");

    assert.strictEqual(page.attributes()["data-theme"], "dark");
    assert.deepStrictEqual(page.bars(), ["dark ground", "dark ground"]);
    assert.deepStrictEqual(page.stored(), { "agent-board.theme": "dark" });
  });

  test("of the system's theme gives each bar its own colour and stores nothing", async () => {
    const { chooseTheme } = await opened({ "agent-board.theme": "light" });
    assert.deepStrictEqual(page.bars(), ["light ground", "light ground"]);

    chooseTheme("system");

    assert.strictEqual(page.attributes()["data-theme"], undefined);
    assert.deepStrictEqual(page.bars(), ["light ground", "dark ground"]);
    assert.deepStrictEqual(page.stored(), {});
  });

  test("of corners shows at once, and only the square ones are stored", async () => {
    const { chooseCorners } = await opened();

    chooseCorners("square");
    assert.strictEqual(page.attributes()["data-corners"], "square");
    assert.deepStrictEqual(page.stored(), { "agent-board.corners": "square" });

    chooseCorners("soft");
    assert.strictEqual(page.attributes()["data-corners"], "soft");
    assert.deepStrictEqual(page.stored(), {});
  });
});
