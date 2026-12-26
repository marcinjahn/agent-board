import type { Locator, Page } from "@playwright/test";

import { shelves } from "./decisions-view";
import { rectangleOf } from "./support/geometry";
import { expect, test } from "./support/test";

test.skip(({ isMobile }) => !isMobile, "the desk has no bar");

const SIZES = [
  { width: 375, height: 553 },
  { width: 667, height: 331 },
  { width: 412, height: 340 },
  { width: 360, height: 296 },
];

/* Whether a title fits the bar depends on the font, so these two leave no doubt: one is whole in
   any font, the other too long for two lines in any. The board cuts a title at 200 characters. */
const SHORT_TITLE = "Loans";
const LONG_TITLE =
  "Catalogue the donated atlases, repair the torn story books, renumber " +
  "every shelf of the reading room before the winter opening and write to " +
  "each volunteer about the new lending desk hours and returns";

const overflows = (locator: Locator) =>
  locator.evaluate(
    (element) =>
      element.scrollWidth > element.clientWidth ||
      element.scrollHeight > element.clientHeight,
  );

/** That each element is visible and inside `box`. */
async function expectWhole(box: Locator, parts: Locator[]): Promise<void> {
  const outer = await rectangleOf(box);
  for (const part of parts) {
    await expect(part).toBeVisible();
    const { left, top, right, bottom } = await rectangleOf(part);
    const name = String(part);
    expect(left, name).toBeGreaterThanOrEqual(outer.left);
    expect(top, name).toBeGreaterThanOrEqual(outer.top);
    expect(right, name).toBeLessThanOrEqual(outer.right + 0.5);
    expect(bottom, name).toBeLessThanOrEqual(outer.bottom + 0.5);
  }
}

/** The window itself, as `rectangleOf` measures elements. */
const windowOf = (page: Page) => page.locator("html");

/**
 * That the one-line state fits its box, or is shortened because the room is used up. A page cannot
 * be asked whether it painted "…", so the computed value is read. Gives whether it is shortened.
 */
async function expectFitsOrShortened(label: Locator, room: Locator) {
  const { cut, textOverflow } = await label.evaluate((element) => ({
    /* Its line is a pixel taller than its box, so only the width tells. */
    cut: element.scrollWidth > element.clientWidth,
    textOverflow: getComputedStyle(element).textOverflow,
  }));
  if (!cut) return false;
  expect(textOverflow, "the state").toBe("ellipsis");
  const { right } = await rectangleOf(label);
  expect(
    Math.abs(right - (await rectangleOf(room)).right),
    "the state is cut where its room ends",
  ).toBeLessThanOrEqual(1);
  return true;
}

/** What holds for the bar whatever the title of the session on screen is. */
async function expectBar(page: Page, width: number): Promise<void> {
  const bar = page.locator("#phone-bar");
  const title = page.locator("#sessions-switch");
  const views = page.locator("#bar-views button");
  const menuButton = page.locator("#control-menu");
  const lead = page.locator("#bar-lead");
  const name = page.locator("#bar-name");
  const label = page.locator("#bar-label");
  const others = page.locator("#bar-others");

  await expect(views).toHaveText([/^Decisions\s*\d+$/, "Control"]);
  await expect(others).toHaveText("+1");

  const { left, top, right } = await rectangleOf(bar);
  expect([left, top, right]).toEqual([0, 0, width]);
  await expectWhole(bar, [
    title,
    lead,
    name,
    others,
    views.first(),
    views.last(),
    menuButton,
  ]);
  for (const part of [lead, others, views.first(), views.last(), menuButton])
    expect(await overflows(part), `${part} is cut off`).toBe(false);
  const across = [];
  for (const part of [title, views.first(), views.last(), menuButton])
    across.push(await rectangleOf(part));
  for (const [index, part] of across.slice(1).entries())
    /* The buttons of the view switch share their border. */
    expect(part.left, "side by side").toBeGreaterThanOrEqual(
      across[index].right - 1,
    );

  const room = title.locator(".bar-text");
  await expectWhole(title, [name, label]);
  await expectFitsOrShortened(label, room);
  await label.evaluate((element) => (element.style.letterSpacing = "100px"));
  await expectWhole(title, [label]);
  expect(await expectFitsOrShortened(label, room), "a wider state").toBe(true);
  await label.evaluate((element) => (element.style.letterSpacing = ""));
}

for (const size of SIZES)
  test(`the phone's bar, its sessions page and its menu fit a window of ${size.width}x${size.height}`, async ({
    page,
    sessions,
  }) => {
    const [short, long] = await sessions.addAll([
      {
        title: SHORT_TITLE,
        items: shelves(),
        turn: { state: "stopped", minutes: 4 },
      },
      {
        title: LONG_TITLE,
        items: { "loan-period": { kind: "decision", title: "How long?" } },
        turn: { state: "stopped", minutes: 9 },
      },
    ]);
    await page.setViewportSize(size);
    const bar = page.locator("#phone-bar");
    const title = page.locator("#sessions-switch");
    const name = page.locator("#bar-name");
    const menuButton = page.locator("#control-menu");
    const menu = page.locator("#control-bar");
    const list = page.locator("#tabs");

    await page.goto(`/#${short.sid}`);
    await expect(page.locator(".wrap")).toHaveAttribute(
      "data-arrangement",
      "phone",
    );
    await expect(name).toHaveText(short.title);
    await expectBar(page, size.width);
    expect(await overflows(name), "the short title is cut").toBe(false);

    await page.goto(`/#${long.sid}`);
    await expect(name).toHaveText(long.title);
    await expectBar(page, size.width);
    expect(await overflows(name), "the long title is shortened").toBe(true);
    const lines = await name.evaluate(
      (element) =>
        element.clientHeight / parseFloat(getComputedStyle(element).lineHeight),
    );
    expect(lines, "lines of the long title").toBeLessThanOrEqual(2);

    await title.click();
    await expect(list).toBeVisible();
    const listed = await rectangleOf(list);
    expect([listed.left, listed.top, listed.right, listed.bottom]).toEqual([
      0,
      (await rectangleOf(bar)).bottom,
      size.width,
      size.height,
    ]);
    await title.click();
    await expect(list).toBeHidden();

    await menuButton.click();
    await expect(menuButton).toHaveAttribute("aria-expanded", "true");
    const end = page.locator("#end-session");
    await expectWhole(windowOf(page), [menu, end]);
    for (const part of [menu, end])
      expect(await overflows(part), `${part} is cut off`).toBe(false);
    await menuButton.click();
    await expect(menuButton).toHaveAttribute("aria-expanded", "false");
    await expect(menu).toBeHidden();
  });
