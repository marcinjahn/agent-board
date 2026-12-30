import assert from "node:assert";
import { afterEach, beforeEach, test, vi } from "vitest";

beforeEach(() => vi.resetModules());
afterEach(() => vi.unstubAllGlobals());

/* The module in a window that notes each title and icon it is given, by default in a browser without
   notifications. `app` is what its navigator can do with the icon of an app. */
async function loaded({
  permission,
  app = {},
}: { permission?: NotificationPermission; app?: object } = {}) {
  const notification = permission && { Notification: { permission } };
  vi.stubGlobal("window", { ...notification });
  vi.stubGlobal("Notification", notification?.Notification);
  vi.stubGlobal("navigator", app);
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
  const { hideNeedsYouCount, nameWindow, showNeedsYouCount } =
    await import("../../src/needs-you.ts");
  return { hideNeedsYouCount, nameWindow, showNeedsYouCount, icons, titles };
}

/* An app's icon that notes what it is told. */
function appIcon() {
  const told: (number | "cleared")[] = [];
  const app = {
    setAppBadge: async (count: number) => void told.push(count),
    clearAppBadge: async () => void told.push("cleared"),
  };
  return { told, app };
}

test("the app's icon carries the count, and none at zero", async () => {
  const { told, app } = appIcon();
  const { showNeedsYouCount } = await loaded({ permission: "granted", app });
  for (const count of [2, 3, 0]) showNeedsYouCount(count);
  assert.deepStrictEqual(told, [2, 3, "cleared"]);
});

test.each(["default", "denied", undefined] as const)(
  "the app's icon is left alone with the permission %s",
  async (permission) => {
    const { told, app } = appIcon();
    const { showNeedsYouCount, titles } = await loaded({ permission, app });
    for (const count of [2, 0]) showNeedsYouCount(count);
    assert.deepStrictEqual(told, []);
    assert.deepStrictEqual(titles, ["(2) agent-board", "agent-board"]);
  },
);

test("while the host is away the tab says no count, and the app's icon keeps the last", async () => {
  const { told, app } = appIcon();
  const { hideNeedsYouCount, showNeedsYouCount, titles } = await loaded({
    permission: "granted",
    app,
  });
  showNeedsYouCount(2);
  hideNeedsYouCount();
  assert.deepStrictEqual(told, [2]);
  assert.deepStrictEqual(titles, ["(2) agent-board", "agent-board"]);
});

const refuses = () => Promise.reject(new Error("no icon"));

test.each([
  ["has neither function", {}],
  ["refuses both", { setAppBadge: refuses, clearAppBadge: refuses }],
])(
  "a browser that %s leaves the title right and says nothing",
  async (_what, app) => {
    const { showNeedsYouCount, titles } = await loaded({
      permission: "granted",
      app,
    });
    const unhandled = vi.fn();
    process.on("unhandledRejection", unhandled);
    try {
      for (const count of [2, 0]) showNeedsYouCount(count);
      await new Promise((resolve) => setTimeout(resolve));
    } finally {
      process.off("unhandledRejection", unhandled);
    }
    assert.strictEqual(unhandled.mock.calls.length, 0);
    assert.deepStrictEqual(titles, ["(2) agent-board", "agent-board"]);
  },
);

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
