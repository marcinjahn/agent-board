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

/** That the page's frame stands on the visible area, from its top to its end. */
async function expectFrameOn(
  page: Page,
  { height, top }: { height: number; top: number },
) {
  const frame = await rectangleOf(page.locator(".wrap"));
  expect(frame.top, "the frame's top").toBeCloseTo(top, 0);
  expect(frame.bottom, "the frame's end").toBeCloseTo(top + height, 0);
}

/** That the field is wholly seen: inside the visible area, below the bar at the area's top. */
async function expectInSight(
  field: Locator,
  area: { height: number; top: number },
) {
  const page = field.page();
  await expectFrameOn(page, area);
  await expectInside(field, area);
  const bar = await rectangleOf(page.locator("#phone-bar"));
  expect(bar.top, "the bar's top").toBeCloseTo(area.top, 0);
  expect(
    (await rectangleOf(field)).top,
    "the field's top",
  ).toBeGreaterThanOrEqual(bar.bottom - 0.5);
  await expectDocumentStill(page);
}

/** The visible area without a keyboard. */
const wholeOf = (page: Page) => ({
  height: page.viewportSize()!.height,
  top: 0,
});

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
    await expect(page.locator("#places-bar")).toBeHidden();
    await expectFrameOn(page, area);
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
    await expect(page.locator("#places-bar")).toBeVisible();
    await expectFrameOn(page, wholeOf(page));
    await expectDocumentStill(page);
  });

  /* Opens the keyboard, takes the focus away, and expects the whole view and one new size. */
  const expectWholeAfterLeaving = async (closes?: () => Promise<void>) => {
    const field = page.locator("#message-text");
    const asked = terminal.frames("fit").length;
    await field.tap();
    await keyboard.leaves(area);
    await runUntil(
      page,
      "the page asks for the size that is left",
      () => terminal.frames("fit").length > asked,
    );
    await page.clock.runFor(SETTLED_MS);
    expect(terminal.frames("fit")).toHaveLength(asked + 1);

    await field.blur();
    await page.clock.runFor(100);
    await closes?.();
    await runUntil(
      page,
      "the page asks for the whole size",
      () => terminal.frames("fit").length > asked + 1,
    );
    await page.clock.runFor(SETTLED_MS);
    const fits = terminal.frames("fit");
    expect(fits).toHaveLength(asked + 2);
    expect(fits.at(-1)).toEqual(before);
    const whole = wholeOf(page);
    await expectFrameOn(page, whole);
    const bar = await rectangleOf(page.locator("#phone-bar"));
    expect(bar.top, "the bar's top").toBeCloseTo(0, 0);
    const inputs = await rectangleOf(page.locator(".control-input"));
    const places = await rectangleOf(page.locator("#places-bar"));
    expect(places.bottom, "the places' end").toBeCloseTo(whole.height, 0);
    expect(inputs.bottom, "the inputs' end").toBeCloseTo(places.top, 0);
  };

  await test.step("so does one that closes late and without an event, after the focus has left", () =>
    expectWholeAfterLeaving(() => keyboard.closesSilently()));

  await test.step("so does one whose visible area never comes back", () =>
    expectWholeAfterLeaving());
});

test("the message box stays in sight with nothing over it, however the keyboard comes", async ({
  page,
  sessions,
  terminal,
}) => {
  const keyboard = await PhoneKeyboard.of(page);
  const { sid } = await sessions.add();
  await openControl(page, terminal, sid);
  const field = page.locator("#message-text");
  const area = { height: 480, top: 40 };
  const settle = () => page.clock.runFor(SETTLED_MS);
  const expectBoxInSight = async () => {
    await expect(field).toBeFocused();
    await expectInSight(field, area);
    const box = await rectangleOf(field);
    const keys = await rectangleOf(page.locator("#key-row"));
    expect(
      Math.min(box.bottom, keys.bottom) - Math.max(box.top, keys.top),
      "how far the key row covers the field",
    ).toBeLessThanOrEqual(0.5);
  };

  await test.step("in two steps, the second after the focus has settled", async () => {
    await field.tap();
    await keyboard.leaves({ height: 620, top: 0 });
    await settle();
    await keyboard.leaves(area);
    await settle();
    await expectBoxInSight();
    await keyboard.closes();
    await settle();
    await expectFrameOn(page, wholeOf(page));
  });

  await test.step("open already, as the focus comes from the terminal", async () => {
    await page.locator("#terminal-frame").tap();
    await expect(page.locator("#terminal-frame textarea")).toBeFocused();
    await keyboard.leaves(area);
    await settle();
    await field.tap();
    await settle();
    await expectBoxInSight();
    await keyboard.closes();
    await settle();
    await expectFrameOn(page, wholeOf(page));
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
  await expectFrameOn(page, area);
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
      await expectFrameOn(page, wholeOf(page));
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
      await expectFrameOn(page, area);
      await expectDocumentStill(page);
    });
  });
});

test.describe("with the keyboard open over the Overview", () => {
  const AREA = { height: 500, top: 0 };
  /* Below the bar, inside AREA and far above the middle of the pane. */
  const NEAR_THE_TOP = 80;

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
    const pane = await rectangleOf(field.page().locator("#page-pane"));
    expect(
      Math.abs(top + height / 2 - (pane.top + pane.height / 2)),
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
      field.page().locator("#page-pane"),
    );
    expect(top, "there is room above").toBeGreaterThan(0);
    expect(top, "there is room below").toBeLessThan(height - visibleHeight);
  }

  test("a tapped answer field is brought into sight above the keyboard, on a page that stands on the visible area", async ({
    page,
    sessions,
    terminal,
  }) => {
    const keyboard = await PhoneKeyboard.of(page);
    const { sid } = await sessions.add({ items: DECISIONS });
    await page.clock.install();
    await page.goto(`/#${sid}`);
    const first = answerOf(page, "shelf-3");
    const second = answerOf(page, "shelf-4");

    await first.tap();
    await keyboard.leaves(AREA);
    await scrollRowTo(page.locator("#page-pane"), second, NEAR_THE_TOP);
    await expect(first).toBeFocused();
    await expectInside(second, AREA);
    await expectOffMiddle(second);

    await second.tap();
    await expect(second).toBeFocused();
    await expectCentred(second);
    await expectInSight(second, AREA);

    /* The browser may move the visible area down. */
    const moved = { height: 500, top: 40 };
    const last = answerOf(page, "shelf-8");
    const settle = () => page.clock.runFor(SETTLED_MS);

    await test.step("at the lists' end, with a keyboard that comes in two steps", async () => {
      await keyboard.closes();
      await settle();
      await last.tap();
      await keyboard.leaves({ height: 650, top: 0 });
      await settle();
      await keyboard.leaves(moved);
      await settle();
      await expect(last).toBeFocused();
      await expect(page.locator("#places-bar")).toBeHidden();
      await expectInSight(last, moved);
    });

    const above = answerOf(page, "shelf-7");
    await test.step("tapped while the keyboard is open", async () => {
      await above.tap();
      await settle();
      await expect(above).toBeFocused();
      await expectInSight(above, moved);
    });

    await test.step("with a visible area that changes late and without an event", async () => {
      const late = { height: 420, top: 60 };
      await keyboard.leavesLate({ height: 560, top: 0 }, late);
      await settle();
      await expect(above).toBeFocused();
      await expectInSight(above, late);
      await keyboard.leaves(moved);
      await settle();
    });

    await test.step("without a focused field the page is whole, though the visible area never comes back", async () => {
      await above.blur();
      await settle();
      await expectFrameOn(page, wholeOf(page));
      await keyboard.leaves(moved);
      await expectFrameOn(page, wholeOf(page));
      await settle();
      await expectFrameOn(page, wholeOf(page));
    });

    await test.step("a field focused again has the page on the visible area again", async () => {
      await above.tap();
      await expect(above).toBeFocused();
      await expectInSight(above, moved);
    });

    await test.step("the closing keyboard gives the whole height back", async () => {
      await keyboard.closes();
      await settle();
      await expectFrameOn(page, wholeOf(page));
      await expect(page.locator("#places-bar")).toBeVisible();
    });
    expect(terminal.frames("fit"), "sizes sent to the session").toEqual([]);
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
    await scrollRowTo(page.locator("#page-pane"), field, NEAR_THE_TOP);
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
