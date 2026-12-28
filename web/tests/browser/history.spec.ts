import type { Page } from "@playwright/test";

import {
  backButton,
  openPlace,
  openSessionMenu,
  sessionMenu,
} from "./navigation";
import { shelves } from "./overview";
import { expect, test } from "./support/test";

/* The address of the page with no session in it, which is a phone's sessions list. */
const LIST = /\/$/;

const entries = (page: Page) => page.evaluate(() => history.length);

const named = (sid: string) => new RegExp(`#${sid}$`);

test("on a phone, going back closes what lies over the page, then leads to the list, then leaves", async ({
  page,
  isMobile,
  sessions,
}) => {
  test.skip(!isMobile, "only a phone's session is a level above the list");
  const { sid } = await sessions.add({
    items: shelves(),
    initiative: {
      name: "catalogue-migration",
      phases: [{ title: "Export the records", status: "in_progress" }],
    },
  });
  await page.goto("/");
  await page.locator(`#tab-${sid}`).click();
  await expect(page).toHaveURL(named(sid));
  const inSession = await entries(page);

  await openPlace(page, "initiative");
  await expect(page).toHaveURL(new RegExp(`#${sid}/initiative$`));
  expect(await entries(page), "a place adds no entry").toBe(inSession);

  await openSessionMenu(page);
  await page.goBack();
  await expect(sessionMenu(page)).toBeHidden();
  await expect(page).toHaveURL(new RegExp(`#${sid}/initiative$`));

  await page.goBack();
  await expect(page).toHaveURL(LIST);
  await expect(page.locator("#tabs")).toBeVisible();

  await page.locator("#settings-open").click();
  await expect(page.locator("#settings")).toBeVisible();
  await page.goBack();
  await expect(page.locator("#settings")).toBeHidden();
  await expect(page).toHaveURL(LIST);
  await expect(page.locator("#tabs")).toBeVisible();

  await page.goBack();
  await expect(page).toHaveURL("about:blank");
});

test("on a desk, going back closes the settings and the shortcuts, and never switches the session", async ({
  page,
  isMobile,
  sessions,
}) => {
  test.skip(isMobile, "a phone has no shortcuts and has levels");
  const [first, second] = await sessions.addAll([{}, {}]);
  await page.goto(`/#${first.sid}`);
  await expect(page.locator("#session")).toBeVisible();
  const atFirst = await entries(page);
  await page.locator(`#tab-${second.sid}`).click();
  await expect(page).toHaveURL(named(second.sid));
  expect(await entries(page), "a session adds no entry").toBe(atFirst);

  await page.locator("#settings-open").click();
  await expect(page.locator("#settings")).toBeVisible();
  await page.goBack();
  await expect(page.locator("#settings")).toBeHidden();
  await expect(page).toHaveURL(named(second.sid));

  await page.keyboard.press("?");
  await expect(page.locator("#shortcuts")).toBeVisible();
  await page.goBack();
  await expect(page.locator("#shortcuts")).toBeHidden();
  await expect(page).toHaveURL(named(second.sid));

  await page.goBack();
  await expect(page).toHaveURL("about:blank");
});

test("the back arrow leads to the list after a reload, and at an address with nothing of the page beneath", async ({
  page,
  isMobile,
  sessions,
}) => {
  test.skip(!isMobile, "only a phone has the arrow");
  const [first, second] = await sessions.addAll([{}, {}]);
  await page.goto("/");
  await page.locator(`#tab-${first.sid}`).click();
  await expect(page).toHaveURL(named(first.sid));
  await page.reload();
  await expect(page.locator("#bar-name")).toHaveText(first.title);
  const reloaded = await entries(page);

  await backButton(page).click();
  await expect(page).toHaveURL(LIST);
  await expect(page.locator("#tabs")).toBeVisible();
  /* The arrow went back, so the session is still ahead. */
  await page.goForward();
  await expect(page).toHaveURL(named(first.sid));
  expect(await entries(page)).toBe(reloaded);

  await page.evaluate((address) => {
    location.hash = address;
  }, second.sid);
  await expect(page.locator("#bar-name")).toHaveText(second.title);
  const typed = await entries(page);
  await backButton(page).click();
  await expect(page).toHaveURL(LIST);
  await expect(page.locator("#tabs")).toBeVisible();
  expect(await entries(page), "the list takes the entry's place").toBe(typed);
});
