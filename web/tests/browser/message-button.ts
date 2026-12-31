/* The message button beside the bar of the places on a phone, and the box that it opens. */

import type { Locator, Page } from "@playwright/test";

import { overviewFoot } from "./overview";
import { expect } from "./support/test";

export const messageButton = (page: Page) => page.locator("#message-button");

export const closeBoxButton = (page: Page) =>
  page.getByRole("button", { name: "Close the message box" });

/**
 * Waits until no motion of the part or of what is in it runs, for its box and its colours to be the
 * final ones. A motion that never ends is not waited for.
 */
export async function atRest(part: Locator): Promise<void> {
  await expect
    .poll(() =>
      part.evaluate(
        (element) =>
          element
            .getAnimations({ subtree: true })
            .filter(
              (motion) =>
                motion.effect?.getComputedTiming().endTime !== Infinity,
            ).length,
      ),
    )
    .toBe(0);
}

export async function expectBoxOpen(page: Page): Promise<void> {
  await expect(overviewFoot(page)).toHaveAttribute("data-floating", "open");
  await atRest(overviewFoot(page));
}

export async function expectBoxClosed(page: Page): Promise<void> {
  await expect(overviewFoot(page)).toHaveAttribute("data-floating", "closed");
  await atRest(overviewFoot(page));
  await atRest(page.locator("#places-bar"));
}

export async function openMessageBox(page: Page): Promise<void> {
  await messageButton(page).tap();
  await expectBoxOpen(page);
}

export async function closeMessageBox(page: Page): Promise<void> {
  await closeBoxButton(page).tap();
  await expectBoxClosed(page);
}
