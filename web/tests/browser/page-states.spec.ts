import type { Page } from "@playwright/test";

import { poll } from "./overview";
import { expect, test } from "./support/test";

const header = (page: Page) => page.locator("#session");

/** Where the lists are shown, and where the page says that there is nothing to list. */
const content = (page: Page) => page.locator("#app");

async function expectNoLists(page: Page) {
  await expect(page.locator("#main-items")).toBeHidden();
  await expect(page.locator("#main-items [data-item]")).toHaveCount(0);
  await expect(page.getByRole("searchbox")).toBeHidden();
}

test(
  "a board that cannot be read says so in the header and lists nothing",
  { tag: "@any-size" },
  async ({ page, board }, testInfo) => {
    const sid = `session-${testInfo.testId}-damaged`;
    board.addDamagedSession(sid);
    try {
      await page.goto(`/#${sid}`);

      const head = header(page);
      await expect(head).toContainText("This board could not be read");
      await expect(head).toContainText(/Why: \S/);
      await expect(head).toContainText(
        "The other sessions are not affected. The board server's log has the details.",
      );
      await expect(head).toContainText("Session ended");
      await expectNoLists(page);
    } finally {
      await board.removeSession(sid);
    }
  },
);

test(
  "until the board is first read, the page says that it loads the sessions",
  { tag: "@any-size" },
  async ({ page, sessions }) => {
    const { sid, title } = await sessions.add();
    let answer = () => {};
    const held = new Promise<void>((resolve) => (answer = resolve));
    await page.route(/\/api\/board(?:\?|$)/, async (route) => {
      await held;
      await route.continue();
    });
    const loading = content(page).getByText("Loading sessions…");

    await page.goto(`/#${sid}`);
    await expect(loading).toBeVisible();
    await expect(header(page)).toBeHidden();
    await expectNoLists(page);

    answer();
    await expect(header(page)).toContainText(title);
    await expect(loading).toHaveCount(0);
  },
);

test(
  "a board without sessions says how to start one, until a session arrives",
  { tag: "@any-size" },
  async ({ page, sessions }) => {
    await page.clock.install();
    await page.goto("/");

    const heading = content(page).getByRole("heading", {
      name: "No sessions on this board yet",
    });
    await expect(heading).toBeVisible();
    await expect(content(page)).toContainText(
      "Start one with New session, or with agent-board launch in a terminal. " +
        "Its queue of things you need to do, decide and merge will appear here.",
    );
    await expect(header(page)).toBeHidden();
    await expectNoLists(page);

    const { title } = await sessions.add();
    await poll(page);
    await expect(header(page)).toContainText(title);
    await expect(heading).toHaveCount(0);
  },
);

test(
  "a board whose sessions have all ended says so, until an open session arrives",
  { tag: "@any-size" },
  async ({ page, sessions }) => {
    await sessions.add({ ended: true });
    await page.clock.install();
    await page.goto("/");

    const heading = content(page).getByRole("heading", {
      name: "No open sessions",
    });
    await expect(heading).toBeVisible();
    await expect(content(page)).toContainText(
      "Sessions whose Claude Code has ended are hidden. " +
        "Bring them back with the “ended” button among the sessions.",
    );
    await expect(header(page)).toBeHidden();
    await expectNoLists(page);

    const { title } = await sessions.add();
    await poll(page);
    await expect(header(page)).toContainText(title);
    await expect(heading).toHaveCount(0);
  },
);
