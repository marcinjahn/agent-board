import type { Page } from "@playwright/test";

import { expect } from "./support/test";

export type Place = "items" | "initiative" | "control";

/** A place of the session, in the bar at the bottom of a phone or in the switch of its header. */
export const placeButton = (page: Page, place: Place) =>
  page.locator(`#place-${place}`);

export async function openPlace(page: Page, place: Place): Promise<void> {
  await placeButton(page, place).click();
  await expect(placeButton(page, place)).toHaveAttribute(
    "aria-current",
    "true",
  );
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
