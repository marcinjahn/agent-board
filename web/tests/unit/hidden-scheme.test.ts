import assert from "node:assert";
import { afterEach, test, vi } from "vitest";

import { chooseTheme } from "../../src/appearance.ts";
import { followHiding } from "../../src/hidden-scheme.ts";

afterEach(() => {
  chooseTheme("system");
  vi.unstubAllGlobals();
});

type Standalone = { displayMode?: boolean; navigatorSays?: boolean };

/* A page followed for hiding, on a system whose scheme and window the test sets. */
function followedPage({ displayMode = false, navigatorSays }: Standalone) {
  const system = { dark: false, displayMode };
  const attributes = new Map<string, string>();
  const page = Object.assign(new EventTarget(), {
    hidden: false,
    documentElement: {
      setAttribute: (name: string, value: string) =>
        attributes.set(name, value),
      removeAttribute: (name: string) => attributes.delete(name),
    },
    querySelectorAll: () => [],
  });
  vi.stubGlobal("document", page);
  vi.stubGlobal("navigator", { standalone: navigatorSays });
  vi.stubGlobal("matchMedia", (query: string) => {
    const matches: Record<string, boolean> = {
      "(prefers-color-scheme: dark)": system.dark,
      "(display-mode: standalone)": system.displayMode,
    };
    return { matches: matches[query] };
  });
  followHiding();

  const show = (hidden: boolean) => {
    page.hidden = hidden;
    page.dispatchEvent(new Event("visibilitychange"));
  };
  return {
    system,
    hide: () => show(true),
    reveal: () => show(false),
    theme: () => attributes.get("data-theme"),
  };
}

test.each([
  ["dark", true],
  ["light", false],
])("a hidden app holds the %s scheme until it is shown", (scheme, dark) => {
  const page = followedPage({ displayMode: true });
  page.system.dark = dark;

  page.hide();
  assert.strictEqual(page.theme(), scheme);

  page.system.dark = !dark;
  assert.strictEqual(page.theme(), scheme);

  page.reveal();
  assert.strictEqual(page.theme(), undefined);
});

test.each([
  ["the display mode", { displayMode: true }],
  ["Apple's navigator.standalone", { navigatorSays: true }],
])("%s alone makes the page an app of its own", (_, standalone) => {
  const page = followedPage(standalone);

  page.hide();

  assert.strictEqual(page.theme(), "light");
});

test("a browser tab is left to follow the system", () => {
  const page = followedPage({ navigatorSays: false });

  page.hide();
  assert.strictEqual(page.theme(), undefined);

  page.reveal();
  assert.strictEqual(page.theme(), undefined);
});

test.each(["dark", "light"] as const)(
  "the chosen %s theme stays through hiding and showing",
  (theme) => {
    const page = followedPage({ displayMode: true });
    page.system.dark = theme !== "dark";
    chooseTheme(theme);

    page.hide();
    assert.strictEqual(page.theme(), theme);

    page.reveal();
    assert.strictEqual(page.theme(), theme);
  },
);

test("a shown page follows the system again, also after it left its own window", () => {
  const page = followedPage({ displayMode: true });
  page.hide();

  page.system.displayMode = false;
  page.reveal();

  assert.strictEqual(page.theme(), undefined);
});

test("whether the page is an app of its own is asked at each hiding", () => {
  const page = followedPage({});
  page.hide();
  page.reveal();

  page.system.displayMode = true;
  page.hide();

  assert.strictEqual(page.theme(), "light");
});
