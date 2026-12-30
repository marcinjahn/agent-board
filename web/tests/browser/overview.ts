import {
  expect,
  type Locator,
  type Page,
  type Response,
} from "@playwright/test";

import { rectangleOf, scrollOf } from "./support/geometry";
import type { Session } from "../../../scripts/lib/throwaway-board.mjs";

/** How often the page asks the server for the board. */
const POLL_MS = 2000;

/** Lets the page's next poll come due. The page's clock has to be installed. */
export async function poll(page: Page): Promise<void> {
  await page.clock.runFor(POLL_MS);
}

/** The page's next read of the board. */
export function boardRead(page: Page): Promise<Response> {
  return page.waitForResponse(/\/api\/board(\?|$)/);
}

/**
 * Keeps every request to `path` from the server until the returned function is called, which each
 * test has to do before it ends. Later requests pass.
 */
export async function hold(page: Page, path: RegExp): Promise<() => void> {
  let release!: () => void;
  const released = new Promise<void>((resolve) => (release = resolve));
  await page.route(path, async (route) => {
    await released;
    await route.continue();
  });
  return release;
}

/** Holds what the user changes of an item. The returned function lets it be saved. */
export async function holdSaves(page: Page): Promise<() => Promise<void>> {
  const path = /\/items\/[^/]+\/user$/;
  const release = await hold(page, path);
  return async () => {
    const saved = page.waitForResponse(path);
    release();
    await saved;
  };
}

export function rowOf(page: Page, item: string): Locator {
  return page.locator(`#main-items [data-item="${item}"]`);
}

/** The sheet of the opened item, phase or task. */
export function openedSheet(page: Page): Locator {
  return page.locator("#opened-row");
}

/** Presses the item's row and returns the sheet that opens for it. */
export async function openItem(page: Page, item: string): Promise<Locator> {
  await rowOf(page, item).click();
  const sheet = openedSheet(page);
  await expect(sheet).toBeVisible();
  return sheet;
}

/** What names the session on screen: the bar where it heads the page, else the header. */
export function sessionName(page: Page, project: string): Locator {
  return page.locator(project === "desk" ? "#session h1" : "#bar-name");
}

export async function closeSheet(page: Page): Promise<void> {
  const sheet = openedSheet(page);
  await sheet.getByRole("button", { name: "Close", exact: true }).click();
  await expect(sheet).toBeHidden();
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

/** What scrolls the lists: their own column at the desk, the pane on a phone. */
export function listsScroller(page: Page, project: string): Locator {
  return page.locator(project === "desk" ? "#main-scroll" : "#page-pane");
}

/** What stands at the foot of the Overview: the message box, or the line in its place. */
export function overviewFoot(page: Page): Locator {
  return page.locator(".overview-foot");
}

/**
 * The lower edge of what the lists are seen in: the desk's foot of the Overview and a phone's row of
 * the places lie over their end.
 */
export async function endOfLists(page: Page, project: string): Promise<number> {
  if (project !== "desk")
    return (await rectangleOf(page.locator("#places-bar"))).top;
  const foot = overviewFoot(page);
  if (await foot.isVisible()) return (await rectangleOf(foot)).top;
  return page.viewportSize()!.height;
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
