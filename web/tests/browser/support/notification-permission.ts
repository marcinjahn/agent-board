import type { Page } from "@playwright/test";

/** A browser that has not been asked about notifications yet and allows them when it is. */
export async function standInPermission(page: Page): Promise<void> {
  await page.addInitScript(() => {
    const KEY = "test.notifications-allowed";
    Object.defineProperty(Notification, "permission", {
      get: () => (sessionStorage.getItem(KEY) ? "granted" : "default"),
    });
    Notification.requestPermission = async () => {
      sessionStorage.setItem(KEY, "asked");
      return "granted";
    };
  });
}
