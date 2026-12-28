import type { Page } from "@playwright/test";

export const settingsSheet = (page: Page) =>
  page.getByRole("dialog", { name: "Settings", exact: true });

export const settingsButton = (page: Page) =>
  page.getByRole("button", { name: "Board settings", exact: true });

/** Opens the board's settings; on a phone their button is on the sessions page. */
export async function openSettings(
  page: Page,
  isMobile: boolean,
): Promise<void> {
  if (isMobile) await page.locator("#sessions-switch").click();
  await settingsButton(page).click();
}
