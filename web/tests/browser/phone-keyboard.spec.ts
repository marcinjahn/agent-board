import type { Locator, Page } from "@playwright/test";

import { openControl, runUntil } from "./control-view";
import { rowOf, scrollRowTo } from "./overview";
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

test.describe("with the keyboard open over the Overview", () => {
  const AREA = { height: 500, top: 0 };
  /* Under the top edge, inside AREA and far above the middle of the page. */
  const NEAR_THE_TOP = 120;

  const DECISIONS = Object.fromEntries(
    Array.from({ length: 8 }, (_, index) => [
      `shelf-${index + 1}`,
      {
        kind: "decision",
        title: `Where does shelf ${index + 1} go?`,
        why: "The new shelves have arrived.",
        order: index + 1,
      },
    ]),
  );

  function answerOf(page: Page, item: string): Locator {
    return rowOf(page, item).getByRole("textbox", { name: "Your answer" });
  }

  async function expectOffMiddle(field: Locator) {
    const { top, height } = await rectangleOf(field);
    const { visibleHeight } = await scrollOf(field.page().locator("html"));
    expect(
      Math.abs(top + height / 2 - visibleHeight / 2),
      "the field's distance from the middle",
    ).toBeGreaterThan(150);
  }

  async function expectCentred(field: Locator) {
    const shown = await rectangleOf(field);
    await field.evaluate((element) =>
      element.scrollIntoView({ block: "center" }),
    );
    const centred = await rectangleOf(field);
    expect(
      Math.abs(shown.top - centred.top),
      "the field's distance from where centring puts it",
    ).toBeLessThan(1);
    const { top, height, visibleHeight } = await scrollOf(
      field.page().locator("html"),
    );
    expect(top, "there is room above").toBeGreaterThan(0);
    expect(top, "there is room below").toBeLessThan(height - visibleHeight);
  }

  test("the next answer field comes to the middle when it is tapped", async ({
    page,
    sessions,
  }) => {
    const keyboard = await PhoneKeyboard.of(page);
    const { sid } = await sessions.add({ items: DECISIONS });
    await page.goto(`/#${sid}`);
    const first = answerOf(page, "shelf-3");
    const second = answerOf(page, "shelf-4");

    await first.tap();
    await keyboard.leaves(AREA);
    await scrollRowTo(page.locator("html"), second, NEAR_THE_TOP);
    await expect(first).toBeFocused();
    await expectInside(second, AREA);
    await expectOffMiddle(second);

    await second.tap();
    await expect(second).toBeFocused();
    await expectCentred(second);
  });

  test("copying leaves the page where it was scrolled to while an answer is typed", async ({
    page,
    sessions,
  }) => {
    const keyboard = await PhoneKeyboard.of(page);
    await page.addInitScript(() => {
      const commands: string[] = [];
      Object.assign(window, { commands });
      Object.defineProperty(navigator, "clipboard", {
        configurable: true,
        value: {
          writeText: async () => {
            throw new Error("refused");
          },
        },
      });
      document.execCommand = (command) => {
        commands.push(command);
        return true;
      };
    });
    const { sid } = await sessions.add({ items: DECISIONS });
    await page.goto(`/#${sid}`);
    const field = answerOf(page, "shelf-4");

    await field.tap();
    await keyboard.leaves(AREA);
    await scrollRowTo(page.locator("html"), field, NEAR_THE_TOP);
    await expect(field).toBeFocused();
    await expectInside(field, AREA);
    await expectOffMiddle(field);
    const before = await rectangleOf(field);

    /* A dispatched click leaves the focus in the field, as a phone's buttons do. */
    await rowOf(page, "shelf-4")
      .getByRole("button", { name: /^Copy this item's id/ })
      .dispatchEvent("click");
    await expect
      .poll(() =>
        page.evaluate(
          () => (window as unknown as { commands: string[] }).commands,
        ),
      )
      .toEqual(["copy"]);

    await expect(field).toBeFocused();
    const after = await rectangleOf(field);
    expect(Math.abs(after.top - before.top), "the field's move").toBeLessThan(
      1,
    );
  });
});
