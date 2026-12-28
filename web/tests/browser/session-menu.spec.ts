import type { Page } from "@playwright/test";

import { BoardReplies, changeSession } from "./board-replies";
import { openControl } from "./control-view";
import {
  closeSessionMenu,
  menuButton,
  openPlace,
  openSessionMenu,
  sessionMenu,
} from "./navigation";
import { shelves } from "./overview";
import { expect, test } from "./support/test";

const STARTING = "opening-hours-1";

const anyEnd = (page: Page) =>
  page.locator("button", { hasText: "End session" });

/** The end of the session is nowhere while the menu is closed, and only in the menu while it is open. */
async function expectEndInMenuAlone(page: Page) {
  await expect(anyEnd(page)).toHaveCount(0);
  await openSessionMenu(page);
  await expect(sessionMenu(page).locator("#end-session")).toBeVisible();
  await expect(anyEnd(page)).toHaveCount(1);
  await closeSessionMenu(page);
  await expect(anyEnd(page)).toHaveCount(0);
}

const expectArrangement = (page: Page, arrangement: "narrow" | "desk") =>
  expect(page.locator(".wrap")).toHaveAttribute(
    "data-arrangement",
    arrangement,
  );

test("in each place of a phone's session, End session is in the menu alone", async ({
  page,
  isMobile,
  sessions,
  terminal,
}) => {
  test.skip(!isMobile, "only a phone shows one place at a time");
  const { sid } = await sessions.add({
    items: shelves(),
    initiative: {
      name: "catalogue-migration",
      phases: [{ title: "Export the records", status: "in_progress" }],
    },
  });
  await openControl(page, terminal, sid);
  await expectEndInMenuAlone(page);
  await openPlace(page, "items");
  await expectEndInMenuAlone(page);
  await openPlace(page, "initiative");
  await expectEndInMenuAlone(page);
});

test("in a narrow window showing Control alone, End session is in the menu alone", async ({
  page,
  isMobile,
  sessions,
  terminal,
}) => {
  test.skip(isMobile, "only a mouse's window is narrow");
  await page.setViewportSize({ width: 1024, height: 768 });
  const { sid } = await sessions.add();
  await page.goto(`/#${sid}/control`);
  await terminal.connected();
  await expectArrangement(page, "narrow");
  await expect(page.locator(".wrap")).toHaveAttribute("data-view", "control");
  await expectEndInMenuAlone(page);
});

test("on a desk with the terminal closed, End session is in the menu alone", async ({
  page,
  isMobile,
  sessions,
  terminal,
}) => {
  test.skip(isMobile, "only a desk has a terminal to close");
  const { sid } = await sessions.add();
  await openControl(page, terminal, sid);
  await expectArrangement(page, "desk");
  await page.locator("#terminal-close").click();
  await expect(page.locator("#terminal-open")).toBeVisible();
  await expectEndInMenuAlone(page);
});

test("for a session that is starting, End session is in the menu alone", async ({
  page,
  terminal,
}) => {
  const directory = "/home/reader/opening-hours";
  await page.route(/\/api\/board(\?|$)/, async (route) => {
    const response = await route.fetch();
    const board = await response.json();
    board.starting = [{ name: STARTING, directory }];
    await route.fulfill({ response, json: board });
  });
  await page.route(`**/api/start/${STARTING}`, (route) =>
    route.fulfill({ json: { sid: null, running: true, directory } }),
  );
  await page.goto(`/#starting:${STARTING}`);
  await terminal.connected();
  await expectEndInMenuAlone(page);
});

test(
  "a session that is not live offers no end, in its menu or elsewhere",
  { tag: "@any-size" },
  async ({ page, sessions }) => {
    const replies = await BoardReplies.of(page);
    const { sid } = await sessions.add();
    replies.change((reply) =>
      changeSession(reply, sid, { live: false, controllable: false }),
    );
    await page.goto(`/#${sid}`);
    await expect(menuButton(page)).toHaveAttribute("aria-disabled", "true");
    /* Playwright waits for an element that says it is disabled; the press goes to it all the same. */
    await menuButton(page).click({ force: true });
    await expect(menuButton(page)).toHaveAttribute("aria-expanded", "false");
    await expect(sessionMenu(page)).toBeHidden();
    await expect(anyEnd(page)).toHaveCount(0);
  },
);
