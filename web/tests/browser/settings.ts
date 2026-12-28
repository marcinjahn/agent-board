import type { Page } from "@playwright/test";

import { backButton, backToList } from "./navigation";
import { expect } from "./support/test";

/* Made up, from a range that is kept for documentation. */
export const ADDRESS = {
  address: "192.0.2.7",
  kind: "address",
  class: "private",
  url: "http://192.0.2.7:7000/",
  listening: true,
  phoneLink: true,
  qrCode: "made-up-code",
};

export async function answerAddresses(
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

export const settingsSheet = (page: Page) =>
  page.getByRole("dialog", { name: "Settings", exact: true });

export const settingsButton = (page: Page) =>
  page.getByRole("button", { name: "Board settings", exact: true });

/** Opens the board's settings; on a phone their button heads the sessions list. */
export async function openSettings(
  page: Page,
  isMobile: boolean,
): Promise<void> {
  if (isMobile) {
    await expect(backButton(page).or(settingsButton(page))).toBeVisible();
    if (await backButton(page).isVisible()) await backToList(page);
  }
  await settingsButton(page).click();
}
