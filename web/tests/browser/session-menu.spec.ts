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
import { rectangleOf, scrollOf } from "./support/geometry";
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

test("on a desk with the terminal closed, End session is in the menu alone", async ({
  page,
  isMobile,
  sessions,
  terminal,
}) => {
  test.skip(isMobile, "only a desk has a terminal to close");
  const { sid } = await sessions.add();
  await openControl(page, terminal, sid);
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
  "the menu of a session that is not live holds Archive session alone, and no end is anywhere",
  { tag: "@any-size" },
  async ({ page, sessions }) => {
    const replies = await BoardReplies.of(page);
    const { sid } = await sessions.add();
    replies.change((reply) =>
      changeSession(reply, sid, { live: false, controllable: false }),
    );
    await page.goto(`/#${sid}`);
    await expect(page.locator("#archive")).toHaveCount(0);
    await openSessionMenu(page);
    await expect(sessionMenu(page).locator("#archive")).toBeFocused();
    await expect(sessionMenu(page).locator(".menu-state")).toHaveCount(0);
    await expect(anyEnd(page)).toHaveCount(0);
  },
);

/** A title with this many characters, of which the board takes 200 at most. */
const titleOf = (length: number) =>
  "Repair the torn atlases and renumber the shelves of the reading room, "
    .repeat(3)
    .slice(0, length);

const titleInMenu = (page: Page, title: string) =>
  sessionMenu(page).getByRole("heading", {
    name: title,
    exact: true,
    level: 3,
  });

test("a phone's menu begins with the whole of a long title", async ({
  page,
  isMobile,
  sessions,
}) => {
  test.skip(!isMobile, "only a phone's menu has the title");
  const { sid, title } = await sessions.add({ title: titleOf(150) });
  await page.goto(`/#${sid}`);

  for (const size of [
    { width: 320, height: 568 },
    { width: 375, height: 667 },
  ])
    await test.step(`${size.width}x${size.height}`, async () => {
      await page.setViewportSize(size);
      await openSessionMenu(page);
      const heading = titleInMenu(page, title);
      await expect(heading).toHaveText(title);
      await expect(heading).toBeInViewport({ ratio: 1 });

      const { width, height, visibleWidth, visibleHeight } =
        await scrollOf(heading);
      expect(width, "the title's width").toBeLessThanOrEqual(visibleWidth);
      expect(height, "the title's height").toBeLessThanOrEqual(visibleHeight);

      const { bottom } = await rectangleOf(heading);
      const others = sessionMenu(page).locator(
        ".pane-body > :not(:first-child)",
      );
      await expect(others).not.toHaveCount(0);
      for (const other of await others.all())
        expect(
          (await rectangleOf(other)).top,
          "what stands below the title",
        ).toBeGreaterThanOrEqual(bottom);
      await closeSessionMenu(page);
    });
});

test("under the longest title every button of a phone's menu can be reached and pressed", async ({
  page,
  isMobile,
  sessions,
}) => {
  test.skip(!isMobile, "only a phone's menu has the title");
  const { sid, title } = await sessions.add({ title: titleOf(200) });
  expect(title).toHaveLength(200);
  await page.setViewportSize({ width: 320, height: 568 });
  await page.goto(`/#${sid}`);
  await openSessionMenu(page);
  await expect(titleInMenu(page, title)).toHaveText(title);

  const menu = sessionMenu(page);
  const close = menu.locator(".sheet-close");
  const expectReachable = async (id: string) => {
    const button = menu.locator(id);
    await button.scrollIntoViewIfNeeded();
    await expect(button).toBeInViewport({ ratio: 1 });
    await expect(close).toBeInViewport({ ratio: 1 });
    return button;
  };
  const press = async (id: string) => (await expectReachable(id)).click();
  /* Checks that a press would reach the button, and leaves the session as it is. */
  const pressForTrial = async (id: string) =>
    (await expectReachable(id)).click({ trial: true });

  await press("#archive");
  await pressForTrial("#archive-confirm");
  await press("#archive-keep");
  await press("#end-session");
  await pressForTrial("#end-confirm");
  await press("#end-cancel");
  await expect(menu.locator("#end-session")).toBeVisible();
  await close.click();
  await expect(menu).toBeHidden();
});

test("the keyboard goes through the buttons of a phone's menu and passes over its title", async ({
  page,
  isMobile,
  sessions,
}) => {
  test.skip(!isMobile, "only a phone's menu has the title");
  const { sid, title } = await sessions.add();
  await page.goto(`/#${sid}`);
  await openSessionMenu(page);
  const menu = sessionMenu(page);
  const archive = menu.locator("#archive");
  await expect(titleInMenu(page, title)).toBeVisible();
  await expect(archive).toBeFocused();

  await page.keyboard.press("Tab");
  await expect(menu.locator("#end-session")).toBeFocused();
  await page.keyboard.press("Shift+Tab");
  await expect(archive).toBeFocused();
  await page.keyboard.press("Shift+Tab");
  await expect(menu.locator(".sheet-close")).toBeFocused();
  await page.keyboard.press("Tab");
  await expect(archive).toBeFocused();
});

test("on a desk the menu does not repeat the title of the header above it", async ({
  page,
  isMobile,
  sessions,
}) => {
  test.skip(isMobile, "a phone's menu has the title");
  const { sid, title } = await sessions.add();
  await page.goto(`/#${sid}`);
  await openSessionMenu(page);
  await expect(sessionMenu(page).locator("#archive")).toBeVisible();
  await expect(sessionMenu(page).getByRole("heading")).toHaveCount(0);
  await expect(sessionMenu(page)).not.toContainText(title);
});
