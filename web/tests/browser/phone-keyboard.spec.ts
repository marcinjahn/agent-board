import type { Locator, Page } from "@playwright/test";

import { openControl, runUntil } from "./control-view";
import { PhoneKeyboard } from "./phone-keyboard";
import { rectangleOf, scrollOf } from "./support/geometry";
import { expect, test } from "./support/test";

test.skip(({ isMobile }) => !isMobile, "only a phone has such a keyboard");

/* Past every settle time of the page, and short of its next reading of a silent connection. */
const SETTLED_MS = 1000;

async function expectInside(
  part: Locator,
  { height, top }: { height: number; top: number },
) {
  const { top: upper, bottom } = await rectangleOf(part);
  expect(upper, "the upper edge").toBeGreaterThanOrEqual(top - 0.5);
  expect(bottom, "the lower edge").toBeLessThanOrEqual(top + height + 0.5);
}

async function expectDocumentStill(page: Page) {
  const { top, left } = await scrollOf(page.locator("html"));
  expect({ top, left }, "the document's scroll position").toEqual({
    top: 0,
    left: 0,
  });
}

test("the on-screen keyboard leaves the message box in sight and resizes the session once", async ({
  page,
  sessions,
  terminal,
}) => {
  const keyboard = await PhoneKeyboard.of(page);
  const { sid } = await sessions.add();
  await openControl(page, terminal, sid);
  const [before] = terminal.frames("fit");
  const area = { height: 480, top: 40 };

  await page.locator("#message-text").tap();
  await keyboard.slides(
    [{ height: 700, top: 0 }, { height: 560, top: 20 }, area],
    60,
  );

  await test.step("every part stays, inside the visible area", async () => {
    for (const part of [
      "#phone-bar",
      "#terminal-frame",
      "#message-box",
      "#key-row",
    ]) {
      await expect(page.locator(part)).toBeVisible();
      await expectInside(page.locator(part), area);
    }
    await expect(page.locator("#message-text")).toBeFocused();
    await expectDocumentStill(page);
  });

  await test.step("one new size, only after the keyboard stands still", async () => {
    expect(terminal.frames("fit")).toHaveLength(1);
    await runUntil(
      page,
      "the page asks for the size that is left",
      () => terminal.frames("fit").length > 1,
    );
    await page.clock.runFor(SETTLED_MS);
    const fits = terminal.frames("fit");
    expect(fits).toHaveLength(2);
    expect(fits[1].cols).toBe(before.cols);
    expect(fits[1].rows).toBeLessThan(before.rows as number);
  });

  await test.step("the closing keyboard gives the room back, by one new size", async () => {
    await keyboard.slides([{ height: 640, top: 10 }], 60);
    await keyboard.closes();
    expect(terminal.frames("fit")).toHaveLength(2);
    await runUntil(
      page,
      "the page asks for the whole size",
      () => terminal.frames("fit").length > 2,
    );
    await page.clock.runFor(SETTLED_MS);
    const fits = terminal.frames("fit");
    expect(fits).toHaveLength(3);
    expect(fits[2]).toEqual(before);
    await expectDocumentStill(page);
  });
});

test("typing in the terminal keeps the terminal in sight above the keyboard", async ({
  page,
  sessions,
  terminal,
}) => {
  const keyboard = await PhoneKeyboard.of(page);
  const { sid } = await sessions.add();
  await openControl(page, terminal, sid);
  const area = { height: 480, top: 40 };

  await page.locator("#terminal-frame").tap();
  await expect(page.locator("#terminal-frame textarea")).toBeFocused();
  await keyboard.leaves(area);
  await page.clock.runFor(SETTLED_MS);

  await expectInside(page.locator("#terminal-frame"), area);
  await expectInside(page.locator("#key-row"), area);
  await expectInside(page.locator("#message-box"), area);
  await expectDocumentStill(page);
});

test.describe("on a phone held sideways", () => {
  test.use({ viewport: { width: 844, height: 390 } });

  test("a low visible area takes the bar and the key row away while a message is typed", async ({
    page,
    sessions,
    terminal,
  }) => {
    const keyboard = await PhoneKeyboard.of(page);
    const { sid } = await sessions.add();
    await openControl(page, terminal, sid);
    const bar = page.locator("#phone-bar");
    const keys = page.locator("#key-row");
    const frame = page.locator("#terminal-frame");
    const message = page.locator("#message-box");
    const area = { height: 190, top: 30 };
    await expect(bar).toBeVisible();

    await page.locator("#message-text").tap();
    await keyboard.leaves(area);
    await page.clock.runFor(SETTLED_MS);
    await expect(bar).toBeHidden();
    await expect(keys).toBeHidden();
    await expectInside(frame, area);
    await expectInside(message, area);

    await test.step("typing in the terminal brings the key row back, not the bar", async () => {
      await frame.tap();
      await page.clock.runFor(SETTLED_MS);
      await expect(bar).toBeHidden();
      await expect(keys).toBeVisible();
      await expectInside(frame, area);
      await expectInside(keys, area);
    });

    await test.step("every part is back once the keyboard is closed", async () => {
      await keyboard.closes();
      await page.clock.runFor(SETTLED_MS);
      for (const part of [bar, keys, frame, message])
        await expect(part).toBeVisible();
      await expectDocumentStill(page);
    });
  });

  test("a squeezed visible area holds only the part being typed in", async ({
    page,
    sessions,
    terminal,
  }) => {
    const keyboard = await PhoneKeyboard.of(page);
    const { sid } = await sessions.add();
    await openControl(page, terminal, sid);
    const bar = page.locator("#phone-bar");
    const keys = page.locator("#key-row");
    const frame = page.locator("#terminal-frame");
    const message = page.locator("#message-box");
    const area = { height: 100, top: 30 };

    await page.locator("#message-text").tap();
    await keyboard.leaves(area);
    await page.clock.runFor(SETTLED_MS);
    for (const part of [bar, keys, frame]) await expect(part).toBeHidden();
    await expectInside(message, area);

    await test.step("a blur brings the other parts back while the area is still low", async () => {
      await page.locator("#message-text").blur();
      await page.clock.runFor(1);
      for (const part of [bar, keys, frame, message])
        await expect(part).toBeVisible();
      await page.clock.runFor(SETTLED_MS + 1000);
      expect(terminal.frames("release")).toHaveLength(0);
    });

    await test.step("the terminal stands alone while it is typed in", async () => {
      await keyboard.closes();
      await page.clock.runFor(SETTLED_MS);
      await frame.tap();
      await keyboard.leaves(area);
      await page.clock.runFor(SETTLED_MS);
      for (const part of [bar, keys, message]) await expect(part).toBeHidden();
      await expectInside(frame, area);
      await expectDocumentStill(page);
    });
  });
});
