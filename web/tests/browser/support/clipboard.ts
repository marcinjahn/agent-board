import type { Page } from "@playwright/test";

/** Keeps what the page copies inside the page, away from the machine's clipboard. */
export async function standInForClipboard(
  page: Page,
): Promise<() => Promise<string[]>> {
  await page.addInitScript(() => {
    const copied: string[] = [];
    Object.assign(window, { copied });
    Object.defineProperty(navigator, "clipboard", {
      configurable: true,
      value: {
        writeText: async (text: string) => {
          copied.push(text);
        },
      },
    });
  });
  return () =>
    page.evaluate(() => (window as unknown as { copied: string[] }).copied);
}
