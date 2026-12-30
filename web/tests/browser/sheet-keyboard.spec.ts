import type { Page } from "@playwright/test";

import { openedSheet, rowOf } from "./overview";
import { PhoneKeyboard } from "./phone-keyboard";
import type { RectsFrom } from "./phone-keyboard";
import { openSettings } from "./settings";
import { rectangleOf, scrollOf } from "./support/geometry";
import { expect, test } from "./support/test";
import type { TestSessions } from "./support/test";

test.skip(({ isMobile }) => !isMobile, "only a phone has such a keyboard");

const FRAME_MS = 17;

/* Past the time for which the page follows a keyboard, and every settle time of the page. */
const SETTLED_MS = 1500;

/* A small phone's window. The keyboard's heights are the usual ones without and with its row of
   suggestions; the height of a browser tab is an assumed one. */
const WINDOWS = [
  { name: "an installed page", height: 667, keyboard: 260 },
  { name: "a browser tab", height: 553, keyboard: 216 },
];

/* So much to read above the answer field that what the sheet holds has to scroll. */
const ITEMS = {
  shelf: {
    kind: "decision",
    title: "Where does the new shelf go?",
    why: "The new shelves have arrived. ".repeat(60),
  },
};

type Setup = {
  page: Page;
  sessions: TestSessions;
  rectsFrom?: RectsFrom;
};

/** Opens the decision's sheet with its field in sight, off the middle of what scrolls. */
async function openDecision({ page, sessions, rectsFrom }: Setup) {
  const keyboard = await PhoneKeyboard.of(page, { rectsFrom });
  const { sid } = await sessions.add({ items: ITEMS });
  await page.clock.install();
  await page.goto(`/#${sid}`);
  const row = rowOf(page, "shelf");
  await expect(row).toBeVisible();
  const rowBefore = await rectangleOf(row);
  await row.tap();
  const sheet = openedSheet(page);
  await expect(sheet).toBeVisible();
  const field = sheet.getByRole("textbox", { name: "Your answer" });
  const save = sheet.getByRole("button", { name: "Save answer" });
  const body = sheet.locator(".pane-body");
  await field.evaluate((element) => element.scrollIntoView({ block: "end" }));

  const settle = () => page.clock.runFor(SETTLED_MS);
  const documentTop = async () => (await scrollOf(page.locator("html"))).top;

  /** The sheet stands on the lower edge of the visible area, and its field and its button are
   * seen whole. */
  const expectAboveKeyboard = async () => {
    await expect(field).toBeFocused();
    const [box, scroller, answer, button] = await Promise.all(
      [sheet, body, field, save].map((part) => keyboard.inVisibleArea(part)),
    );
    const found = JSON.stringify({ box, scroller, answer, button });
    expect(box.top, `the sheet's top, ${found}`).toBeGreaterThanOrEqual(-0.5);
    expect(box.bottom, `the sheet's end, ${found}`).toBeCloseTo(
      box.areaHeight,
      0,
    );
    expect(answer.top, `the field's top, ${found}`).toBeGreaterThanOrEqual(
      Math.max(scroller.top, 0) - 0.5,
    );
    expect(answer.bottom, `the field's end, ${found}`).toBeLessThanOrEqual(
      Math.min(scroller.bottom, box.areaHeight) + 0.5,
    );
    expect(button.top, `the button's top, ${found}`).toBeGreaterThanOrEqual(
      scroller.bottom - 0.5,
    );
    expect(button.bottom, `the button's end, ${found}`).toBeLessThanOrEqual(
      box.areaHeight + 0.5,
    );
  };

  /** What closing the keyboard has to put back. */
  const standing = async () => ({
    sheet: await rectangleOf(sheet),
    bodyTop: (await scrollOf(body)).top,
    documentTop: await documentTop(),
    row: await rectangleOf(row),
    placesBar: await page.locator("#places-bar").isVisible(),
  });

  return {
    keyboard,
    row,
    rowBefore,
    sheet,
    field,
    body,
    settle,
    documentTop,
    expectAboveKeyboard,
    standing,
  };
}

for (const { name, height, keyboard: covered } of WINDOWS) {
  const area = { height: height - covered, top: covered };

  test.describe(`in the window of ${name}`, () => {
    test.use({ viewport: { width: 375, height } });

    for (const rectsFrom of ["window", "visible area"] as const) {
      test.describe(`with rectangles counted from the ${rectsFrom}`, () => {
        test("the sheet and its field stand in a visible area that was moved down, a frame after it", async ({
          page,
          sessions,
        }) => {
          const { keyboard, field, settle, expectAboveKeyboard } =
            await openDecision({ page, sessions, rectsFrom });
          await field.tap();
          await keyboard.leaves(area);
          await page.clock.runFor(FRAME_MS);
          await expectAboveKeyboard();
          await expect(page.locator("#places-bar")).toBeHidden();
          await settle();
          await expectAboveKeyboard();
        });

        test("the sheet follows a visible area that moves late and silently, and one that only scrolls", async ({
          page,
          sessions,
        }) => {
          const { keyboard, field, settle, expectAboveKeyboard } =
            await openDecision({ page, sessions, rectsFrom });
          await field.tap();
          await keyboard.leaves({ height: area.height, top: 0 });
          await keyboard.movesSilentlyAfter(300, area.top);
          await settle();
          await expectAboveKeyboard();

          await keyboard.scrollsTo(area.top - 60);
          await page.clock.runFor(FRAME_MS);
          await expectAboveKeyboard();
        });
      });
    }

    test("a scroll of the document by the browser is undone, and the page behind keeps its place", async ({
      page,
      sessions,
    }) => {
      const {
        keyboard,
        row,
        rowBefore,
        field,
        settle,
        documentTop,
        expectAboveKeyboard,
      } = await openDecision({ page, sessions });
      await field.tap();
      await keyboard.scrollsDocumentTo(200);
      await keyboard.leaves(area);
      await page.clock.runFor(FRAME_MS);
      expect(await documentTop(), "a frame after the keyboard").toBe(0);
      await expectAboveKeyboard();

      await page.clock.runFor(300);
      await keyboard.scrollsDocumentTo(120);
      await page.clock.runFor(FRAME_MS);
      expect(await documentTop(), "while the page still follows").toBe(0);

      await settle();
      await field.blur();
      await keyboard.closes();
      await settle();
      expect(await documentTop(), "after the keyboard").toBe(0);
      expect(await rectangleOf(row)).toEqual(rowBefore);
    });

    const closings = {
      "the field loses the focus": async ({
        keyboard,
        field,
      }: Awaited<ReturnType<typeof openDecision>>) => {
        await field.blur();
        await keyboard.closes();
      },
      "the keyboard is dismissed and the field keeps the focus": async ({
        keyboard,
      }: Awaited<ReturnType<typeof openDecision>>) => keyboard.closes(),
    };
    for (const [closing, close] of Object.entries(closings))
      test(`everything is back where it was once ${closing}`, async ({
        page,
        sessions,
      }) => {
        const opened = await openDecision({ page, sessions });
        const before = await opened.standing();
        await opened.field.tap();
        await opened.keyboard.scrollsDocumentTo(200);
        await opened.keyboard.leaves(area);
        await opened.settle();
        await opened.expectAboveKeyboard();
        await close(opened);
        await opened.settle();
        expect(await opened.standing()).toEqual(before);
      });

    test("everything is back where it was once the sheet closes with the keyboard up", async ({
      page,
      sessions,
    }) => {
      const opened = await openDecision({ page, sessions });
      const { keyboard, row, rowBefore, sheet, field, body, settle } = opened;
      const before = await opened.standing();
      await field.tap();
      await keyboard.scrollsDocumentTo(200);
      await keyboard.leaves(area);
      await settle();
      await sheet.getByRole("button", { name: "Close", exact: true }).tap();
      await expect(sheet).toBeHidden();
      await keyboard.closes();
      await settle();
      expect(await opened.documentTop()).toBe(0);
      expect(await rectangleOf(row)).toEqual(rowBefore);
      await expect(page.locator("#places-bar")).toBeVisible();

      await row.tap();
      await expect(sheet).toBeVisible();
      expect(await rectangleOf(sheet)).toEqual(before.sheet);
      expect((await scrollOf(body)).top, "the body starts anew").toBe(0);
    });

    /* Fields that nothing in the page's code names, put into sheets that have none of their own. */
    const others = [
      {
        what: "a text area in the settings",
        open: (page: Page) => openSettings(page, true),
        markup: `<textarea id="note" rows="2"></textarea>`,
      },
      {
        what: "a search field in the session's menu",
        open: (page: Page) =>
          page.getByRole("button", { name: "Session menu" }).tap(),
        markup: `<input id="note" type="search">`,
      },
    ];
    for (const { what, open, markup } of others)
      test(`${what} stands above the keyboard with its label`, async ({
        page,
        sessions,
      }) => {
        const keyboard = await PhoneKeyboard.of(page);
        const { sid } = await sessions.add({ items: ITEMS });
        await page.clock.install();
        await page.goto(`/#${sid}`);
        await expect(rowOf(page, "shelf")).toBeVisible();
        await open(page);
        const sheet = page.locator("dialog.sheet[open]");
        await expect(sheet).toBeVisible();
        await sheet.locator(".pane-body").evaluate((body, field) => {
          body.insertAdjacentHTML(
            "beforeend",
            `<p style="height: 900px"></p><label for="note">Note</label><br>${field}`,
          );
        }, markup);
        const field = sheet.locator("#note");
        await field.tap();
        await keyboard.leaves(area);
        await page.clock.runFor(FRAME_MS);

        const [box, label, note] = await Promise.all(
          [sheet, sheet.getByText("Note", { exact: true }), field].map((part) =>
            keyboard.inVisibleArea(part),
          ),
        );
        expect(box.top).toBeGreaterThanOrEqual(-0.5);
        expect(box.bottom).toBeCloseTo(box.areaHeight, 0);
        expect(label.top).toBeGreaterThanOrEqual(box.top);
        expect(note.bottom).toBeLessThanOrEqual(box.areaHeight + 0.5);
        await expect(page.locator("#places-bar")).toBeHidden();
      });

    test("a touch does not end the following, and a reader keeps their place once it rests", async ({
      page,
      sessions,
    }) => {
      const { keyboard, field, body, settle, expectAboveKeyboard } =
        await openDecision({ page, sessions });
      const touch = () =>
        body.evaluate((element) => {
          element.dispatchEvent(new TouchEvent("touchmove", { bubbles: true }));
        });
      await field.tap();
      await keyboard.leaves({ height: area.height, top: 0 });
      await page.clock.runFor(100);
      await touch();
      await keyboard.movesSilentlyAfter(200, area.top);
      await settle();
      await expectAboveKeyboard();

      await touch();
      await body.evaluate((element) => (element.scrollTop = 0));
      await keyboard.scrollsTo(area.top - 60);
      await settle();
      expect((await scrollOf(body)).top, "the reader's place").toBe(0);

      await keyboard.leaves({ height: area.height - 10, top: area.top });
      await page.clock.runFor(FRAME_MS);
      await expectAboveKeyboard();
    });
  });
}
