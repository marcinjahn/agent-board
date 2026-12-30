import type { Page } from "@playwright/test";

import { expect } from "./support/test";

export type Place = "items" | "initiative" | "control";

/** What leads to a place of the session: a button of the floating bar, or a tab of the header. */
export const placeButton = (page: Page, place: Place) =>
  page.locator(`#place-${place}`);

const CHOSEN = '[role="tab"][aria-selected="true"], [aria-current="true"]';

/** Waits until the button or the tab of `place` says that it is the chosen one. */
export async function expectPlaceChosen(
  page: Page,
  place: Place,
): Promise<void> {
  await expect(
    placeButton(page, place).and(page.locator(CHOSEN)),
    `${place} is the chosen place`,
  ).toHaveCount(1);
}

export async function openPlace(page: Page, place: Place): Promise<void> {
  await placeButton(page, place).click();
  await expectPlaceChosen(page, place);
}

/** The way from a session up to the list, on a phone. */
export const backButton = (page: Page) => page.locator("#sessions-back");

export async function backToList(page: Page): Promise<void> {
  await backButton(page).click();
  await expect(page.locator("#tabs")).toBeVisible();
}

export const menuButton = (page: Page) => page.locator("#control-menu");

/** What the session's menu holds: a sheet on a phone, a panel under its button elsewhere. */
export const sessionMenu = (page: Page) => page.locator("#session-menu");

export async function openSessionMenu(page: Page): Promise<void> {
  await menuButton(page).click();
  await expect(sessionMenu(page)).toBeVisible();
}

export async function closeSessionMenu(page: Page): Promise<void> {
  await page.keyboard.press("Escape");
  await expect(sessionMenu(page)).toBeHidden();
}
