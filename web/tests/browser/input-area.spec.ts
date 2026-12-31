import type { Page } from "@playwright/test";

import { openControl, runUntil, terminalShows } from "./control-view";
import {
  expectNoLines,
  expectNoLinesInRow,
  expectOneRow,
  expectShapes,
  expectSideEdges,
  fillOf,
  messageRow,
} from "./message-row";
import { PhoneKeyboard } from "./phone-keyboard";
import { computedColour } from "./support/colours";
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

/* What a face or a control keeps to the screen's side where no safe area keeps more. */
const LEAST_TO_EDGE = 7;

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
  const controls = [box.locator(".image-add"), box.locator(".message-send")];
  const faces = keys ? await row.locator(".key-face").all() : [];
  const buttons = [
    ...controls,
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
  const clear = Math.max(LEAST_TO_EDGE, inset);
  for (const part of [...controls, field, ...faces]) {
    const { left, right } = await rectangleOf(part);
    expect(
      Math.min(left - seen.left, seen.right - right),
      `from ${part} to the nearer side of the screen`,
    ).toBeGreaterThanOrEqual(clear - SLACK);
  }
  for (const part of [...controls, ...faces])
    expect(
      (await inkOf(part, part)).cutOff,
      `how far the content of ${part} reaches out of it`,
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

async function openInputs(
  page: Page,
  terminal: Parameters<typeof openControl>[1],
  sid: string,
  isMobile: boolean,
) {
  await openControl(page, terminal, sid);
  const row = messageRow(page, "control");
  if (isMobile) await row.field.tap();
  await page.clock.runFor(SETTLED_MS);
  return row;
}

async function openKeyboard(
  page: Page,
  keyboard: PhoneKeyboard,
  height: number,
) {
  await keyboard.leaves({ height, top: 0 });
  await page.clock.runFor(SETTLED_MS);
  await expect(page.locator(".wrap")).toHaveAttribute(
    "data-keyboard",
    "session",
  );
}

for (const { width, height, oneRow } of [
  { width: 360, height: 640, oneRow: false },
  { width: 375, height: 667, oneRow: false },
  { width: 744, height: 1133, oneRow: false },
  { width: 1133, height: 744, oneRow: false },
  { width: 667, height: 375, oneRow: true },
])
  testOnKeptSession.describe(
    `the inputs by touch at ${width}x${height}`,
    () => {
      testOnKeptSession.use({ viewport: { width, height } });
      testOnKeptSession.skip(({ isMobile }) => !isMobile, "a desk has a mouse");

      testOnKeptSession(
        "the message row has one height and one lower edge, and 8 px between its controls",
        async ({ page, isMobile, keptSession: { sid }, terminal }) => {
          const row = await openInputs(page, terminal, sid, isMobile);
          await expectOneRow(row, 44);

          if (!oneRow) return;
          await testOnKeptSession.step(
            "the keys stand at that edge",
            async () => {
              await row.field.fill("Shelf one\nShelf two\nShelf three");
              const field = await rectangleOf(row.field);
              const keys = await rectangleOf(page.locator("#key-row"));
              expect(field.height).toBeGreaterThan(keys.height + 40);
              expect(keys.bottom).toBeCloseTo(field.bottom, 1);
            },
          );
        },
      );

      testOnKeptSession(
        "8 px over the message row, between it and the keys and under the keys, and the same side edges",
        async ({ page, isMobile, keptSession: { sid }, terminal }) => {
          const row = await openInputs(page, terminal, sid, isMobile);
          const expectPlaces = async () => {
            const inputs = await rectangleOf(page.locator(".control-input"));
            const box = await rectangleOf(row.box);
            const faces = page.locator("#key-row .key-face");
            const first = await rectangleOf(faces.first());
            const last = await rectangleOf(faces.last());
            expect(box.top - inputs.top, "over the row").toBeCloseTo(8, 1);
            if (oneRow) {
              expect(first.left - box.right, "beside Send").toBeCloseTo(8, 1);
              return;
            }
            expect(first.top - box.bottom, "over the keys").toBeCloseTo(8, 1);
            await expectSideEdges(row, { left: first.left, right: last.right });
          };
          await expectPlaces();

          const keys = await rectangleOf(page.locator("#key-row"));
          const places = page.locator("#places-bar");
          const below = (await places.isVisible())
            ? (await rectangleOf(places)).top
            : height;
          expect(below - keys.bottom, "under the keys").toBeGreaterThanOrEqual(
            8 - SLACK,
          );

          await testOnKeptSession.step("in a wide font", async () => {
            await useWideFont(page);
            await page.clock.runFor(SETTLED_MS);
            await expectPlaces();
          });
        },
      );
    },
  );

/* `before` is the height that the inputs had with less space round the message row. */
for (const { width, height, aboveKeyboard, before } of [
  { width: 360, height: 640, aboveKeyboard: 400, before: 100 },
  { width: 375, height: 667, aboveKeyboard: 400, before: 100 },
  { width: 744, height: 1133, aboveKeyboard: 760, before: 100 },
])
  testOnKeptSession.describe(
    `the inputs over a keyboard at ${width}x${height}`,
    () => {
      testOnKeptSession.use({ viewport: { width, height } });

      testOnKeptSession(
        "they take at most 8 px more of the terminal, and end 4 px over the keyboard",
        async ({ page, isMobile, keptSession: { sid }, terminal }) => {
          testOnKeptSession.skip(!isMobile, "a desk has no on-screen keyboard");
          const keyboard = await PhoneKeyboard.of(page);
          await openInputs(page, terminal, sid, isMobile);
          await openKeyboard(page, keyboard, aboveKeyboard);

          const inputs = await rectangleOf(page.locator(".control-input"));
          expect(inputs.height).toBeLessThanOrEqual(before + 8 + SLACK);
          const keys = await rectangleOf(page.locator("#key-row"));
          expect(aboveKeyboard - keys.bottom).toBeCloseTo(4, 1);
        },
      );
    },
  );

testOnKeptSession(
  "the message row at a desk has one height and one lower edge, and 8 px between its controls",
  async ({ page, isMobile, keptSession: { sid }, terminal }) => {
    testOnKeptSession.skip(isMobile, "a phone has no mouse");
    const row = await openInputs(page, terminal, sid, isMobile);
    await expectOneRow(row, 34);
    const inputs = page.locator(".control-input");
    const { left, right } = await inputs.evaluate((element) => {
      const { left, right } = element.getBoundingClientRect();
      const style = getComputedStyle(element);
      return {
        left: left + parseFloat(style.paddingLeft),
        right: right - parseFloat(style.paddingRight),
      };
    });
    await expectSideEdges(row, { left, right });
  },
);

testOnKeptSession(
  "nothing of the message row has a line round it, and the picture button is a circle",
  async ({ page, isMobile, keptSession: { sid }, terminal }) => {
    const row = await openInputs(page, terminal, sid, isMobile);
    await expectShapes(page, row);
    await expectNoLinesInRow(page, row);

    await testOnKeptSession.step("without a connection", async () => {
      await terminal.close();
      await runUntil(page, "Send is switched off", () => row.send.isDisabled());
      for (const control of [row.picture, row.field, row.send])
        await expectNoLines(control, "without a connection");
    });
  },
);

testOnKeptSession(
  "the field has an edge where more contrast is asked for, and with forced colours",
  async ({ page, isMobile, keptSession: { sid }, terminal }) => {
    const { field } = await openInputs(page, terminal, sid, isMobile);
    await field.blur();
    const edge = () =>
      field.evaluate((element) => getComputedStyle(element).borderTopColor);

    await page.emulateMedia({ contrast: "more" });
    await expect.poll(edge).toBe(await computedColour(page, "var(--edge)"));

    await page.emulateMedia({ contrast: null });
    await expect.poll(edge).toBe("rgba(0, 0, 0, 0)");
    await page.emulateMedia({ forcedColors: "active" });
    await expect.poll(edge).not.toBe("rgba(0, 0, 0, 0)");
  },
);

testOnKeptSession(
  "the message row is filled for the ground it stands on, also while the keyboard is open",
  async ({ page, isMobile, keptSession: { sid }, terminal }) => {
    const keyboard = await PhoneKeyboard.of(page);
    const { picture, field } = await openInputs(page, terminal, sid, isMobile);
    const expectFills = async (fills: { picture: string; field: string }) => {
      await expect
        .poll(() => fillOf(picture))
        .toBe(await computedColour(page, fills.picture));
      await expect
        .poll(() => fillOf(field))
        .toBe(await computedColour(page, fills.field));
    };

    for (const colorScheme of ["light", "dark"] as const)
      await testOnKeptSession.step(colorScheme, async () => {
        await page.emulateMedia({ colorScheme });
        await expectFills({
          picture: "var(--message-fill)",
          field: "var(--message-fill)",
        });
        if (!isMobile) return;

        await openKeyboard(page, keyboard, 400);
        await expectFills({
          picture: "var(--keyboard-function)",
          field: "var(--keyboard-field)",
        });
        for (const control of [picture, field])
          await expectNoLines(control, "while the keyboard is open");
        await keyboard.closes();
        await page.clock.runFor(SETTLED_MS);
      });
  },
);

testOnKeptSession.describe("how to type in the terminal", () => {
  testOnKeptSession.use({ viewport: { width: 1133, height: 744 } });

  testOnKeptSession(
    "the bar names a key and a click with a mouse, and a tap by touch",
    async ({ page, isMobile, keptSession: { sid }, terminal }) => {
      await openInputs(page, terminal, sid, isMobile);
      const hint = page.locator("#control-keys");
      await messageRow(page, "control").field.focus();
      await page.clock.runFor(SETTLED_MS);
      await expect(hint).toBeVisible();
      await expect(hint).toHaveText(
        isMobile ? "tap to type here" : "i or click to type here",
      );
      await expect(hint.locator("kbd")).toHaveCount(isMobile ? 0 : 1);
    },
  );
});
