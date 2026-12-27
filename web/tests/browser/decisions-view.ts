import { expect, type Locator, type Page } from "@playwright/test";

import { scrollOf } from "./support/geometry";
import type { Session } from "../../../scripts/lib/throwaway-board.mjs";

/** How often the page asks the server for the board. */
const POLL_MS = 2000;

/** Lets the page's next poll come due. The page's clock has to be installed. */
export async function poll(page: Page): Promise<void> {
  await page.clock.runFor(POLL_MS);
}

export function rowOf(page: Page, item: string): Locator {
  return page.locator(`#main-items [data-item="${item}"]`);
}

/** The rows of the page's own lists, open and finished, without those of a custom view. */
export function itemRows(page: Page): Locator {
  return page.locator("#main-items [data-item]:not(.custom-view *)");
}

/** Actions `shelf-01`, `shelf-02`, ..., enough of them to scroll through at any size. */
export function shelves(count = 20): NonNullable<Session["items"]> {
  return Object.fromEntries(
    Array.from({ length: count }, (_, index) => {
      const number = String(index + 1).padStart(2, "0");
      return [
        `shelf-${number}`,
        {
          kind: "action",
          title: `Label shelf ${number}`,
          why: "The new labels are printed and lie on the returns desk.",
          order: (index + 1) * 10,
        },
      ];
    }),
  );
}

/** What scrolls the lists: their own column at the desk, the document on a phone. */
export function listsScroller(page: Page, project: string): Locator {
  return page.locator(project === "desk" ? "#main-scroll" : "html");
}

/** Scrolls until `row` stands `below` px under the window's top edge. */
export async function scrollRowTo(
  scroller: Locator,
  row: Locator,
  below: number,
): Promise<void> {
  const target = await row.elementHandle();
  await scroller.evaluate(
    (element, [row, below]) =>
      element.scrollBy({
        top: row!.getBoundingClientRect().top - below,
        behavior: "instant",
      }),
    [target, below] as const,
  );
  const { top, height, visibleHeight } = await scrollOf(scroller);
  expect(top, "the lists are scrolled").toBeGreaterThan(0);
  expect(top, "there is more below").toBeLessThan(height - visibleHeight);
}

export function storedValue(page: Page, key: string): Promise<string | null> {
  return page.evaluate((name) => localStorage.getItem(name), key);
}
