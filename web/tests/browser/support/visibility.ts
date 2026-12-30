import type { Page } from "@playwright/test";

/** Hides the page or shows it, as a change of apps does. */
export async function setHidden(page: Page, hidden: boolean): Promise<void> {
  await page.evaluate((hidden) => {
    Object.defineProperties(document, {
      hidden: { configurable: true, get: () => hidden },
      visibilityState: {
        configurable: true,
        get: () => (hidden ? "hidden" : "visible"),
      },
    });
    document.dispatchEvent(new Event("visibilitychange"));
  }, hidden);
}

/** Leaves the page and returns to it. */
export async function leaveAndReturn(page: Page): Promise<void> {
  await setHidden(page, true);
  await setHidden(page, false);
}
