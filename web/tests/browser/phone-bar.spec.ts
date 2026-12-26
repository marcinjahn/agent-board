import type { Locator, Page } from "@playwright/test";

import { shelves } from "./decisions-view";
import { rectangleOf } from "./support/geometry";
import { expect, test } from "./support/test";

test.skip(({ isMobile }) => !isMobile, "the desk has no bar");

/* `shortened`: the title and the state do not fit the bar's title button and end in "…". */
const SIZES = [
  { width: 375, height: 553, shortened: false },
  { width: 667, height: 331, shortened: false },
  { width: 412, height: 340, shortened: false },
  { width: 360, height: 296, shortened: true },
];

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

test("the phone's bar, its sessions page and its menu fit the further phone sizes", async ({
  page,
  sessions,
}) => {
  const [first] = await sessions.addAll([
    { items: shelves(), turn: { state: "stopped", minutes: 4 } },
    {
      items: { "loan-period": { kind: "decision", title: "How long?" } },
      turn: { state: "stopped", minutes: 9 },
    },
  ]);
  await page.goto(`/#${first.sid}`);
  const bar = page.locator("#phone-bar");
  const title = page.locator("#sessions-switch");
  const views = page.locator("#bar-views button");
  const menuButton = page.locator("#control-menu");
  const menu = page.locator("#control-bar");
  const list = page.locator("#tabs");

  for (const { shortened, ...size } of SIZES) {
    await test.step(`${size.width}x${size.height}`, async () => {
      await page.setViewportSize(size);
      await expect(page.locator(".wrap")).toHaveAttribute(
        "data-arrangement",
        "phone",
      );
      await expect(title).toContainText(first.title);
      await expect(views).toHaveText([/^Decisions\s*\d+$/, "Control"]);
      await expect(page.locator("#bar-others")).toHaveText("+1");

      const { left, top, right } = await rectangleOf(bar);
      expect([left, top, right]).toEqual([0, 0, size.width]);
      await expectWhole(bar, [
        title,
        page.locator("#bar-lead"),
        page.locator("#bar-name"),
        page.locator("#bar-others"),
        views.first(),
        views.last(),
        menuButton,
      ]);
      for (const part of [
        page.locator("#bar-lead"),
        page.locator("#bar-others"),
        views.first(),
        views.last(),
        menuButton,
      ])
        expect(await overflows(part), `${part} is cut off`).toBe(false);
      expect(await overflows(page.locator("#bar-name")), "the title").toBe(
        shortened,
      );
      /* Its line is a pixel taller than its box, so only the width tells. */
      expect(
        await page
          .locator("#bar-label")
          .evaluate((label) => label.scrollWidth > label.clientWidth),
        "the state",
      ).toBe(shortened);
      const across = [];
      for (const part of [title, views.first(), views.last(), menuButton])
        across.push(await rectangleOf(part));
      for (const [index, part] of across.slice(1).entries())
        /* The buttons of the view switch share their border. */
        expect(part.left, "side by side").toBeGreaterThanOrEqual(
          across[index].right - 1,
        );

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
  }
});
