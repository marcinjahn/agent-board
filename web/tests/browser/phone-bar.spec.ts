import type { Locator, Page } from "@playwright/test";

import {
  backButton,
  backToList,
  menuButton,
  openPlace,
  openSessionMenu,
  placeButton,
  sessionMenu,
} from "./navigation";
import { shelves } from "./overview";
import { rectangleOf } from "./support/geometry";
import { expect, test } from "./support/test";
import { useWideFont } from "./support/wide-font";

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

test("the bar says that a session is idle, and that one has ended", async ({
  page,
  sessions,
}) => {
  const [idle, ended] = await sessions.addAll([{}, { ended: true }]);
  const label = page.locator("#bar-label");

  await page.goto(`/#${idle.sid}`);
  await expect(label).toHaveText("Idle");

  await page.goto(`/#${ended.sid}`);
  await expect(label).toHaveText("Ended");
});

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

/** That nothing of the state's words is cut off: its line is a pixel taller than its box, so only
    the width tells. */
async function expectWordsWhole(page: Page): Promise<void> {
  const label = page.locator("#bar-label");
  await expectWhole(page.locator("#phone-bar .bar-text"), [label]);
  expect(
    await label.evaluate(
      (element) => element.scrollWidth <= element.clientWidth,
    ),
    "the state's words are whole",
  ).toBe(true);
}

/** What holds for the bars whatever the title of the session on screen is. */
async function expectBars(
  page: Page,
  size: { width: number; height: number },
): Promise<void> {
  const bar = page.locator("#phone-bar");
  const places = page.locator("#places-bar");
  const text = bar.locator(".bar-text");
  const name = page.locator("#bar-name");
  const back = backButton(page);
  const others = back.locator(".count");
  const items = placeButton(page, "items");
  const control = placeButton(page, "control");

  await expect(places.locator("button")).toHaveText([/Items$/, "Control"]);
  await expect(items.locator(".count")).toHaveText(/^\d+$/);
  await expect(others).toHaveText("1");

  const top = await rectangleOf(bar);
  expect([top.left, top.top, top.right]).toEqual([0, 0, size.width]);
  const bottom = await rectangleOf(places);
  expect([bottom.left, bottom.right, bottom.bottom]).toEqual([
    0,
    size.width,
    size.height,
  ]);
  await expectWhole(bar, [back, others, name, menuButton(page)]);
  await expectWhole(places, [items, control]);
  for (const part of [back, others, menuButton(page), items, control])
    expect(await overflows(part), `${part} is cut off`).toBe(false);
  for (const row of [
    [back, text, menuButton(page)],
    [items, control],
  ]) {
    const across = [];
    for (const part of row) across.push(await rectangleOf(part));
    for (const [index, part] of across.slice(1).entries())
      expect(part.left, "side by side").toBeGreaterThanOrEqual(
        across[index].right - 1,
      );
  }
  await expectWordsWhole(page);
}

test("the bars, the sessions list and the menu fit a phone's windows", async ({
  page,
  sessions,
  terminal,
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
  const bar = page.locator("#phone-bar");
  const name = page.locator("#bar-name");
  const list = page.locator("#tabs");
  const foot = page.locator(".list-foot");

  await page.goto(`/#${short.sid}`);
  await expect(page.locator(".wrap")).toHaveAttribute(
    "data-arrangement",
    "phone",
  );
  for (const size of SIZES)
    await test.step(`${size.width}x${size.height}`, async () => {
      await page.setViewportSize(size);
      await expect(name).toHaveText(short.title);
      await expectBars(page, size);
      expect(await overflows(name), "the short title is cut").toBe(false);

      await backToList(page);
      await expect(list).toBeVisible();
      const listed = await rectangleOf(page.locator("#page-pane"));
      expect([listed.left, listed.top, listed.right]).toEqual([
        0,
        (await rectangleOf(bar)).bottom,
        size.width,
      ]);
      const under = await rectangleOf(foot);
      expect([under.top, under.bottom]).toEqual([listed.bottom, size.height]);
      await expectWhole(foot, [page.locator("#start-open")]);

      await page.locator(`#tab-${long.sid}`).click();
      await expect(name).toHaveText(long.title);
      await expectBars(page, size);
      expect(await overflows(name), "the long title is shortened").toBe(true);
      const lines = await name.evaluate(
        (element) =>
          element.clientHeight /
          parseFloat(getComputedStyle(element).lineHeight),
      );
      expect(lines, "lines of the long title").toBeLessThanOrEqual(2);

      await openSessionMenu(page);
      await expect(menuButton(page)).toHaveAttribute("aria-expanded", "true");
      const menu = sessionMenu(page);
      const end = page.locator("#end-session");
      /* The page's frame, which fills the window. */
      await expectWhole(page.locator(".wrap"), [menu, end]);
      for (const part of [menu, end])
        expect(await overflows(part), `${part} is cut off`).toBe(false);
      await menu.locator(".sheet-close").click();
      await expect(menu).toBeHidden();
      await expect(menuButton(page)).toHaveAttribute("aria-expanded", "false");

      await backToList(page);
      await page.locator(`#tab-${short.sid}`).click();
    });

  /* What the terminal says has no limit to its length, unlike the state's words. */
  await openPlace(page, "control");
  await terminal.connected();
  terminal.refuse();
  await terminal.close();
  const note = page.locator("#bar-note");
  await expect(note).toBeVisible();
  await note.evaluate((element) => (element.style.letterSpacing = "100px"));
  await expectWhole(bar.locator(".bar-text"), [note]);
  await expect(note).toHaveCSS("text-overflow", "ellipsis");
  expect(
    await note.evaluate((element) => element.scrollWidth > element.clientWidth),
    "a longer note is shortened",
  ).toBe(true);
});

test("with ten other sessions waiting and a wide font, the state is whole and the name is cut", async ({
  page,
  sessions,
}) => {
  const [shown] = await sessions.addAll(
    Array.from({ length: 11 }, (_, index) => ({
      title: index ? undefined : LONG_TITLE,
      items: {
        "loan-period": { kind: "decision" as const, title: "How long?" },
      },
      turn: { state: "stopped" as const, minutes: 4 + index },
    })),
  );
  await page.setViewportSize({ width: 375, height: 553 });
  await page.goto(`/#${shown.sid}`);
  await useWideFont(page);
  const name = page.locator("#bar-name");
  await expect(name).toHaveText(shown.title);
  const others = backButton(page).locator(".count");
  await expect(others).toHaveText("10");

  await expectWhole(page.locator("#phone-bar"), [
    backButton(page),
    others,
    name,
    menuButton(page),
  ]);
  await expectWordsWhole(page);
  expect(await overflows(name), "the name is cut").toBe(true);
});
