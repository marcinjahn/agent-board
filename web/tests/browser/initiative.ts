import { expect, type Locator, type Page } from "@playwright/test";

import { openedSheet } from "./overview";
import { scrollOf } from "./support/geometry";

export const section = (page: Page) => page.locator('[data-view="initiative"]');

/** The row of a phase, or of one of its tasks. */
export const stepRow = (
  page: Page,
  phase: number | string,
  task?: number | string,
) =>
  section(page).locator(
    `[data-step$="/phase/${phase}${task === undefined ? "" : `/task/${task}`}"]`,
  );

/** What the open sheet says under `name`. */
export const factOf = (page: Page, name: string) =>
  openedSheet(page)
    .getByRole("term")
    .filter({ hasText: new RegExp(`^${name}$`) })
    .locator("xpath=following-sibling::dd");

export async function openStep(page: Page, row: Locator): Promise<void> {
  await row.click();
  await expect(openedSheet(page)).toBeVisible();
}

export async function openPlan(page: Page, sid: string): Promise<void> {
  await page.goto(`/#${sid}/initiative`);
  await expect(section(page).locator("[data-step]").first()).toBeVisible();
}

export async function expectNoSidewaysScrolling(page: Page): Promise<void> {
  for (const scroller of ["html", "#page-pane", "#main-scroll"]) {
    const { width, visibleWidth } = await scrollOf(page.locator(scroller));
    expect(width, `the width of ${scroller}`).toBeLessThanOrEqual(visibleWidth);
  }
}
