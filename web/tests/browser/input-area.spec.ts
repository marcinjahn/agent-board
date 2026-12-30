import type { Page } from "@playwright/test";

import { openControl, terminalShows } from "./control-view";
import { PhoneKeyboard } from "./phone-keyboard";
import { inkOf, rectangleOf, scrollOf } from "./support/geometry";
import { expect, testOnKeptSession } from "./support/test";
import { useWideFont } from "./support/wide-font";

/* Past every settle time of the page, and short of its next reading of a silent connection. */
const SETTLED_MS = 1000;

/* Browsers place a box on parts of a pixel. */
const SLACK = 0.5;

const TOUCH_SIZES = [
  { width: 375, height: 667, aboveKeyboard: 400 },
  { width: 744, height: 1133, aboveKeyboard: 760 },
  { width: 1133, height: 744, aboveKeyboard: 400 },
];

const SIDE_INSETS = [0, 20];

const MESSAGE = '.message-box[data-place="control"]';

/** Gives the window safe areas at its sides, as a rounded screen has. */
async function setSideInsets(page: Page, inset: number) {
  const devtools = await page.context().newCDPSession(page);
  await devtools.send("Emulation.setSafeAreaInsetsOverride", {
    insets: { left: inset, right: inset },
  });
}

/** That nothing of the message row, and of the key row where there is one, is cut at a side. */
async function expectNothingCut(
  page: Page,
  { inset, keys }: { inset: number; keys: boolean },
) {
  const box = page.locator(MESSAGE);
  const field = box.locator(".message-text");
  const row = page.locator("#key-row");
  const buttons = [
    box.locator(".image-add"),
    box.locator(".message-send"),
    ...(keys ? await row.getByRole("button").all() : []),
  ];
  const holders = [page.locator(".control-input"), box, ...(keys ? [row] : [])];
  if (keys) await expect(row.getByRole("button")).toHaveCount(8);
  else await expect(row).toBeHidden();

  const seen = await page.evaluate(() => {
    const { offsetLeft, width } = window.visualViewport!;
    return { left: offsetLeft, right: offsetLeft + width };
  });
  expect(seen, "the visible area's sides").toEqual({
    left: 0,
    right: page.viewportSize()!.width,
  });
  for (const part of [...buttons, field]) {
    await expect(part).toBeVisible();
    const { left, right } = await rectangleOf(part);
    expect(left, `the left edge of ${part}`).toBeGreaterThanOrEqual(
      seen.left + inset - SLACK,
    );
    expect(right, `the right edge of ${part}`).toBeLessThanOrEqual(
      seen.right - inset + SLACK,
    );
  }
  for (const button of buttons)
    expect(
      (await inkOf(button, button)).cutOff,
      `how far the content of ${button} reaches out of it`,
    ).toBeLessThanOrEqual(SLACK);
  for (const holder of [...holders, field]) {
    const { width, visibleWidth } = await scrollOf(holder);
    expect(width, `the width of what ${holder} holds`).toBeLessThanOrEqual(
      visibleWidth,
    );
  }
}

async function openWithWideOutput(
  page: Page,
  terminal: Parameters<typeof openControl>[1],
  sid: string,
  inset: number,
) {
  await setSideInsets(page, inset);
  terminal.screen = `Shelf list ${"0123456789".repeat(30)}`;
  await openControl(page, terminal, sid);
  await terminalShows(page, "Shelf list");
  expect(
    await page
      .locator(".wrap")
      .evaluate((wrap) => [
        getComputedStyle(wrap).getPropertyValue("--inset-left"),
        getComputedStyle(wrap).getPropertyValue("--inset-right"),
      ]),
    "the safe areas the page sees",
  ).toEqual([`${inset}px`, `${inset}px`]);
}

for (const inset of SIDE_INSETS) {
  for (const { width, height, aboveKeyboard } of TOUCH_SIZES)
    testOnKeptSession.describe(`by touch at ${width}x${height}`, () => {
      testOnKeptSession.use({ viewport: { width, height } });

      testOnKeptSession(
        `nothing cut in the message row and the key row with safe areas of ${inset} px`,
        async ({ page, isMobile, keptSession: { sid }, terminal }) => {
          testOnKeptSession.skip(!isMobile, "a desk has a mouse");
          const keyboard = await PhoneKeyboard.of(page);
          await openWithWideOutput(page, terminal, sid, inset);
          /* Beside the Overview the keys show only while the focus is in the Control view. */
          await page.locator(`${MESSAGE} .message-text`).tap();
          await page.clock.runFor(SETTLED_MS);

          const expectWithAndWithoutKeyboard = async () => {
            await expectNothingCut(page, { inset, keys: true });
            await keyboard.leaves({ height: aboveKeyboard, top: 0 });
            await page.clock.runFor(SETTLED_MS);
            await expect(page.locator(".wrap")).toHaveAttribute(
              "data-keyboard",
              "session",
            );
            await expectNothingCut(page, { inset, keys: true });
          };
          await expectWithAndWithoutKeyboard();

          await testOnKeptSession.step("in a wide font", async () => {
            await keyboard.closes();
            await useWideFont(page);
            await page.clock.runFor(SETTLED_MS);
            await expect(page.locator(".wrap")).not.toHaveAttribute(
              "data-keyboard",
            );
            await expectWithAndWithoutKeyboard();
          });
        },
      );
    });

  testOnKeptSession(
    `nothing cut in the message row at a desk with safe areas of ${inset} px`,
    async ({ page, isMobile, keptSession: { sid }, terminal }) => {
      testOnKeptSession.skip(isMobile, "a phone has no mouse");
      await openWithWideOutput(page, terminal, sid, inset);
      await expectNothingCut(page, { inset, keys: false });

      await testOnKeptSession.step("in a wide font", async () => {
        await useWideFont(page);
        await page.clock.runFor(SETTLED_MS);
        await expectNothingCut(page, { inset, keys: false });
      });
    },
  );
}
