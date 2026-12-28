import type { Page } from "@playwright/test";

import {
  hold,
  listsScroller,
  rowOf,
  scrollRowTo,
  shelves,
} from "./decisions-view";
import { openSettings, settingsButton, settingsSheet } from "./settings";
import { rectangleOf, scrollOf } from "./support/geometry";
import { expect, test } from "./support/test";

/* Made up, from a range that is kept for documentation. */
const ADDRESS = {
  address: "192.0.2.7",
  kind: "address",
  class: "private",
  url: "http://192.0.2.7:7000/",
  listening: true,
  phoneLink: true,
  qrCode: "made-up-code",
};

async function answerAddresses(
  page: Page,
  { wildcardConfigured = false } = {},
): Promise<void> {
  await page.route(/\/api\/addresses$/, (route) =>
    route.fulfill({
      json: {
        addresses: [ADDRESS],
        publicAddressesAllowed: false,
        wildcardConfigured,
      },
    }),
  );
}

test("at the desk the settings open over the page, which takes no key meanwhile", async ({
  page,
  context,
  sessions,
  isMobile,
}) => {
  test.skip(isMobile, "a phone has no sessions column");
  await context.grantPermissions(["notifications"]);
  await page.route(/\/api\/push$/, (route) =>
    route.fulfill({
      json: {
        on: false,
        reason: "it is set to off",
        maySubscribe: false,
        reasonNot: "push notifications are off",
      },
    }),
  );
  await answerAddresses(page);
  const [{ sid }] = await sessions.addAll([{ items: shelves(3) }, {}]);
  await page.goto(`/#${sid}`);
  const address = new RegExp(`#${sid}$`);
  const column = page.locator("#sessions");
  const button = settingsButton(page);
  const sheet = settingsSheet(page);
  const cursor = rowOf(page, "shelf-02");

  await expect(rowOf(page, "shelf-01")).toBeVisible();
  await page.keyboard.press("j");
  await page.keyboard.press("j");
  await expect(cursor).toBeFocused();
  await expect(button).toHaveText("");

  await button.click();

  await expect(sheet.locator("#notify button")).toHaveCount(3);
  await expect(sheet.locator("#reach")).toContainText(ADDRESS.address);
  await expect(sheet.locator("#key-list")).toBeVisible();
  await expect(column.locator("#notify, #reach, #key-list")).toHaveCount(0);
  await expect(column.getByText(ADDRESS.address)).toHaveCount(0);

  const closings = [
    () => sheet.getByRole("button", { name: "Close", exact: true }).click(),
    () => page.keyboard.press("Escape"),
    /* The dimmed page, well beside the panel. */
    () => page.mouse.click(20, 20),
  ];
  for (const [index, close] of closings.entries()) {
    if (index > 0) await button.click();
    await expect(sheet).toBeVisible();
    await close();
    await expect(sheet).toBeHidden();
    await expect(button).toBeFocused();
  }

  await button.click();
  const toggle = sheet.locator("#notify button").first();
  await toggle.click();
  await expect(toggle).toHaveText("Turn off");
  await expect(toggle).toBeEnabled();
  await toggle.focus();
  for (const key of ["j", "k", "h", "l", "/"]) {
    await page.keyboard.press(key);
    await expect(page, `${key} keeps the session`).toHaveURL(address);
    await expect(cursor, `${key} keeps the cursor`).toHaveAttribute(
      "tabindex",
      "0",
    );
  }
  for (const [key, text] of [
    ["Space", "Turn on"],
    ["Enter", "Turn off"],
  ]) {
    await page.keyboard.press(key);
    await expect(toggle).toHaveText(text);
    await expect(toggle).toBeEnabled();
  }
  await expect(toggle).toBeFocused();
  await expect(page).toHaveURL(address);
  await expect(cursor).toHaveAttribute("tabindex", "0");
  await expect(page.locator("#main-items input:checked")).toHaveCount(0);
  await expect(page.locator("#q")).not.toBeFocused();

  await page.keyboard.press("Escape");
  await page.setViewportSize({ width: 1000, height: 900 });
  await button.click();

  await expect(sheet).toBeVisible();
  const { width, height } = await rectangleOf(sheet);
  expect(width).toBeLessThanOrEqual(480);
  expect(height).toBeLessThanOrEqual(0.85 * 900);
});

test("on a phone the settings fill the screen, and one Escape closes one thing", async ({
  page,
  sessions,
  isMobile,
}) => {
  test.skip(!isMobile, "the desk has no sessions page");
  await page.setViewportSize({ width: 375, height: 667 });
  const { sid } = await sessions.add({ items: shelves() });
  await page.goto(`/#${sid}`);
  const scroller = listsScroller(page, "phone");
  const list = page.locator("#tabs");
  const button = settingsButton(page);
  const sheet = settingsSheet(page);
  await expect(rowOf(page, "shelf-01")).toBeVisible();
  await expect(page.locator("#notify, #reach, #key-list")).toHaveCount(0);
  await scrollRowTo(scroller, rowOf(page, "shelf-10"), 250);
  const { top: place } = await scrollOf(scroller);

  await openSettings(page, isMobile);

  await expect(sheet).toBeVisible();
  expect(await rectangleOf(sheet)).toMatchObject({
    left: 0,
    top: 0,
    width: 375,
    height: 667,
  });

  await page.keyboard.press("Escape");

  await expect(sheet).toBeHidden();
  await expect(list).toBeVisible();
  await expect(button).toBeFocused();
  await expect(button).toHaveText("Settings");

  await page.keyboard.press("Escape");

  await expect(list).toBeHidden();
  const { top } = await scrollOf(scroller);
  expect(Math.abs(top - place), "the page keeps its place").toBeLessThanOrEqual(
    1,
  );
});

test("the warning of how widely the board listens is in sight without the settings", async ({
  page,
  isMobile,
}) => {
  await answerAddresses(page, { wildcardConfigured: true });
  await page.goto("/");
  const warnings = page.locator("#board-warnings");
  const sheet = settingsSheet(page);

  await expect(warnings).toBeVisible();
  await expect(warnings).toContainText("The board listens on every network");
  await expect(sheet).toBeHidden();

  /* A touch screen offers no phone link. */
  if (isMobile) return;
  await openSettings(page, isMobile);
  const open = sheet.getByRole("button", {
    name: "Open on phone",
    exact: true,
  });
  const panel = sheet.locator("#phone-panel");
  await open.click();
  await expect(panel).toBeVisible();

  await page.keyboard.press("Escape");

  await expect(panel).toBeHidden();
  await expect(sheet).toBeVisible();
  await expect(open).toBeFocused();

  await page.keyboard.press("Escape");

  await expect(sheet).toBeHidden();
  await expect(settingsButton(page)).toBeFocused();
});

test("the settings open while the board is still being read", async ({
  page,
  isMobile,
}) => {
  const release = await hold(page, /\/api\/board(?:\?|$)/);
  await page.goto("/");
  const newSession = page.locator("#start-open");

  await openSettings(page, isMobile);

  await expect(settingsSheet(page)).toBeVisible();
  await expect(newSession).toBeHidden();

  release();
  await expect(newSession).toBeVisible();
});
