import type { Locator, Page } from "@playwright/test";

import { resizeWindow } from "./control-view";
import { backToList } from "./navigation";
import { openedSheet, rowOf } from "./overview";
import { PhoneKeyboard } from "./phone-keyboard";
import type { RectsFrom } from "./phone-keyboard";
import { openSettings } from "./settings";
import { rectangleOf, scrollOf } from "./support/geometry";
import { expect, test } from "./support/test";
import type { TestSessions } from "./support/test";

/* By the project and not by `isMobile`, which the case with a mouse sets off. */
test.skip(
  () => test.info().project.name !== "phone",
  "only a phone has such a keyboard",
);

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
  press?: "tap" | "click";
};

/** Opens the decision's sheet with its field in sight, off the middle of what scrolls. */
async function openDecision({
  page,
  sessions,
  rectsFrom,
  press = "tap",
}: Setup) {
  const keyboard = await PhoneKeyboard.of(page, { rectsFrom });
  const { sid } = await sessions.add({ items: ITEMS });
  await page.clock.install();
  await page.goto(`/#${sid}`);
  const row = rowOf(page, "shelf");
  await expect(row).toBeVisible();
  const rowBefore = await rectangleOf(row);
  await row[press]();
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
    save,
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
        what: "a search field in the settings",
        open: (page: Page) => openSettings(page, true),
        markup: `<input id="note" type="search">`,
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

    test("a checkbox in the settings changes nothing", async ({
      page,
      sessions,
    }) => {
      await PhoneKeyboard.of(page);
      await sessions.add({ items: ITEMS });
      await page.clock.install();
      await page.goto("/");
      await openSettings(page, true);
      const sheet = page.locator("dialog.sheet[open]");
      await expect(sheet).toBeVisible();
      await sheet.locator(".pane-body").evaluate((body) => {
        body.insertAdjacentHTML(
          "afterbegin",
          `<label><input id="flag" type="checkbox">Flag</label>`,
        );
      });
      await page.clock.runFor(SETTLED_MS);
      const before = await rectangleOf(sheet);

      await sheet.locator("#flag").tap();
      await page.clock.runFor(SETTLED_MS);

      await expect(sheet.locator("#flag")).toBeChecked();
      expect(await rectangleOf(sheet)).toEqual(before);
      await expect(sheet).not.toHaveAttribute("data-room");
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

const PHONE_HEIGHT = 667;

/** A report with a reply under way has the most buttons of any foot with a field. */
const REPORT = {
  shelf: {
    kind: "report",
    title: "The new shelves have arrived",
    body: "The new shelves have arrived. ".repeat(60),
  },
};

type Typed = {
  what: string;
  open: (
    page: Page,
    sessions: TestSessions,
  ) => Promise<{ field: Locator; send: Locator }>;
};

const TYPED: Typed[] = [
  {
    what: "a decision's answer",
    open: async (page, sessions) => {
      const { sid } = await sessions.add({ items: ITEMS });
      await page.goto(`/#${sid}`);
      await rowOf(page, "shelf").tap();
      const sheet = openedSheet(page);
      const field = sheet.getByRole("textbox", { name: "Your answer" });
      await field.tap();
      return {
        field,
        send: sheet.getByRole("button", { name: "Save answer" }),
      };
    },
  },
  {
    what: "a report's reply",
    open: async (page, sessions) => {
      const { sid } = await sessions.add({ items: REPORT });
      await page.goto(`/#${sid}`);
      await rowOf(page, "shelf").tap();
      const sheet = openedSheet(page);
      await sheet.getByRole("button", { name: "Reply…" }).tap();
      const field = sheet.getByRole("textbox", { name: "Your reply" });
      await expect(field).toBeFocused();
      await field.tap();
      return { field, send: sheet.getByRole("button", { name: "Send reply" }) };
    },
  },
];

async function openTyped(page: Page, sessions: TestSessions, typed: Typed) {
  const keyboard = await PhoneKeyboard.of(page);
  await page.clock.install();
  const { field, send } = await typed.open(page, sessions);
  const sheet = openedSheet(page);
  /** Leaves `height` pixels above the keyboard, and gives the page one frame. */
  const leaves = async (height: number) => {
    await keyboard.leaves({ height, top: PHONE_HEIGHT - height });
    await page.clock.runFor(FRAME_MS);
  };
  const seen = (part: Locator) => keyboard.inVisibleArea(part);
  return { keyboard, sheet, field, send, leaves, seen };
}

/** The sheet takes all that is seen, its head is one line, and the field is whole in what scrolls,
 * which keeps room. */
async function expectShortSheet(
  { sheet, field, seen }: Awaited<ReturnType<typeof openTyped>>,
  height: number,
) {
  const scrollsAll = height < 220;
  const [box, head, scroller, answer] = await Promise.all(
    [
      sheet,
      sheet.locator(".pane-head"),
      sheet.locator(scrollsAll ? ".sheet-content" : ".pane-body"),
      field,
    ].map(seen),
  );
  const found = JSON.stringify({ box, head, scroller, answer });
  expect(box.top, `the sheet's top, ${found}`).toBeCloseTo(0, 0);
  expect(box.bottom, `the sheet's end, ${found}`).toBeCloseTo(height, 0);
  expect(head.bottom - head.top, `the head, ${found}`).toBeLessThan(60);
  expect(
    scroller.bottom - scroller.top,
    `the room, ${found}`,
  ).toBeGreaterThanOrEqual(96);
  expect(answer.top, `the field's top, ${found}`).toBeGreaterThanOrEqual(
    scroller.top - 0.5,
  );
  expect(answer.bottom, `the field's end, ${found}`).toBeLessThanOrEqual(
    Math.min(scroller.bottom, height) + 0.5,
  );
  await expect(
    sheet.getByRole("button", { name: "Close", exact: true }),
  ).toBeInViewport({ ratio: 1 });
}

/** Scrolls to the button and expects it whole in the visible area with nothing over it. */
async function expectReachable(
  { send, seen }: Awaited<ReturnType<typeof openTyped>>,
  height: number,
) {
  await send.scrollIntoViewIfNeeded();
  const { top, bottom } = await seen(send);
  expect(top, "the button's top").toBeGreaterThanOrEqual(-0.5);
  expect(bottom, "the button's end").toBeLessThanOrEqual(height + 0.5);
  expect(
    await send.evaluate((button) => {
      const { left, top, width, height } = button.getBoundingClientRect();
      return button.contains(
        document.elementFromPoint(left + width / 2, top + height / 2),
      );
    }),
    "nothing lies over the button",
  ).toBe(true);
}

/** Types, and sends by the button, which has to carry what was typed. */
async function sendAnswer(
  page: Page,
  { field, send }: Awaited<ReturnType<typeof openTyped>>,
) {
  await field.fill("By the window");
  const posted = page.waitForRequest(
    (request) => request.method() === "POST" && /\/user$/.test(request.url()),
  );
  await send.tap();
  expect((await posted).postDataJSON()).toEqual({ answer: "By the window" });
}

for (const width of [375, 320]) {
  test.describe(`with little left above the keyboard, ${width} pixels wide`, () => {
    test.use({ viewport: { width, height: PHONE_HEIGHT } });

    for (const typed of TYPED) {
      /* 220 is the lowest at which the foot stays where it is. */
      for (const height of [300, 250, 220]) {
        test(`${typed.what} and its button are seen at ${height} pixels, and the button sends`, async ({
          page,
          sessions,
        }) => {
          const opened = await openTyped(page, sessions, typed);
          await opened.leaves(height);
          await expectShortSheet(opened, height);
          const [body, button] = await Promise.all(
            [opened.sheet.locator(".pane-body"), opened.send].map(opened.seen),
          );
          expect(button.top, "under what scrolls").toBeGreaterThanOrEqual(
            body.bottom - 0.5,
          );
          expect(button.bottom, "above the keyboard").toBeLessThanOrEqual(
            height + 0.5,
          );
          await sendAnswer(page, opened);
        });
      }

      for (const height of [219, 200]) {
        test(`${typed.what} is seen at ${height} pixels, and its button is scrolled to and sends`, async ({
          page,
          sessions,
        }) => {
          const opened = await openTyped(page, sessions, typed);
          await opened.leaves(height);
          await expectShortSheet(opened, height);
          await expectReachable(opened, height);
          await sendAnswer(page, opened);
        });
      }
    }

    test("the foot is fixed again, and the sheet as before, once there is room", async ({
      page,
      sessions,
    }) => {
      const opened = await openTyped(page, sessions, TYPED[0]);
      const { sheet, send, leaves, seen } = opened;
      const body = sheet.locator(".pane-body");
      await leaves(200);
      await expectReachable(opened, 200);
      await leaves(400);
      await expect(sheet).not.toHaveAttribute("data-room");
      const [scroller, button, box] = await Promise.all(
        [body, send, sheet].map(seen),
      );
      expect(button.top).toBeGreaterThanOrEqual(scroller.bottom - 0.5);
      expect(box.bottom).toBeCloseTo(400, 0);
      expect(box.top, "not all of it").toBeGreaterThan(0);
      expect((await scrollOf(sheet.locator(".sheet-content"))).top).toBe(0);
    });
  });
}

test.describe("over a keyboard that leaves very little and closes late", () => {
  test.use({ viewport: { width: 375, height: PHONE_HEIGHT } });

  test("everything is back where it was once the field loses the focus before the height grows", async ({
    page,
    sessions,
  }) => {
    const opened = await openDecision({ page, sessions });
    const { keyboard, sheet, field, settle, standing } = opened;
    const before = await standing();
    await field.tap();
    await keyboard.leaves({ height: 300, top: PHONE_HEIGHT - 300 });
    await page.clock.runFor(FRAME_MS);
    await keyboard.leaves({ height: 200, top: PHONE_HEIGHT - 200 });
    await settle();
    await expect(sheet).toHaveAttribute("data-room", "scrolling-foot");
    await field.blur();
    await settle();
    await keyboard.closes();
    await settle();
    expect(await standing()).toEqual(before);
  });
});

test.describe("in a window that the keyboard itself shrinks, as on Android", () => {
  test.use({ viewport: { width: 375, height: PHONE_HEIGHT } });

  test("the sheet stands as over a keyboard that covers the page, and the field moves once", async ({
    page,
    sessions,
  }) => {
    const opened = await openDecision({ page, sessions });
    const { keyboard, sheet, field, save, settle, expectAboveKeyboard } =
      opened;
    const height = 407;
    const rectangles = () =>
      Promise.all(
        [sheet, field, save].map((part) => keyboard.inVisibleArea(part)),
      );

    await field.tap();
    await keyboard.leaves({ height, top: 0 });
    await settle();
    const covered = await rectangles();
    await field.blur();
    await keyboard.closes();
    await settle();

    await field.tap();
    await settle();
    await resizeWindow(page, height - PHONE_HEIGHT);
    const tops: number[] = [];
    for (let frame = 0; frame < 30; frame++) {
      await page.clock.runFor(FRAME_MS);
      tops.push((await keyboard.inVisibleArea(field)).top);
    }
    await settle();
    await expectAboveKeyboard();
    expect(await rectangles()).toEqual(covered);
    expect(new Set(tops), "the field's places after the keyboard").toEqual(
      new Set([covered[1].top]),
    );
  });
});

/* The keyboards of a tablet, whose window the page shows in panes. */
for (const viewport of [
  { width: 1133, height: 744 },
  { width: 744, height: 1133 },
]) {
  test.describe(`on a tablet of ${viewport.width} by ${viewport.height}`, () => {
    test.use({ viewport });

    /* The second leaves less than 360 pixels on the lower of the two windows. */
    for (const covered of [340, 390]) {
      test(`a docked keyboard of ${covered} pixels leaves the sheet, its field and its button in sight`, async ({
        page,
        sessions,
      }) => {
        const { keyboard, sheet, field, save, settle } = await openDecision({
          page,
          sessions,
        });
        const height = viewport.height - covered;
        await field.tap();
        await keyboard.leaves({ height, top: 0 });
        await settle();
        for (const part of [sheet, field, save]) {
          const { top, bottom } = await keyboard.inVisibleArea(part);
          expect(top).toBeGreaterThanOrEqual(-0.5);
          expect(bottom).toBeLessThanOrEqual(height + 0.5);
        }
      });
    }
  });
}

/* A floating or split keyboard takes nothing from the visible area, and neither does a hardware
   one. */
for (const viewport of [
  { width: 375, height: PHONE_HEIGHT },
  { width: 667, height: 340 },
  { width: 1133, height: 744 },
]) {
  test.describe(`in a window of ${viewport.width} by ${viewport.height}`, () => {
    test.use({ viewport });

    test("a focus that leaves the visible area as it was moves nothing", async ({
      page,
      sessions,
    }) => {
      const opened = await openDecision({ page, sessions });
      const { keyboard, sheet, field, settle, standing } = opened;
      const before = await standing();
      await field.tap();
      await settle();
      expect(await standing()).toEqual(before);
      await keyboard.leaves({ height: viewport.height, top: 0 });
      await settle();
      expect(await standing()).toEqual(before);
      await expect(sheet).not.toHaveAttribute("data-room");
    });
  });
}

test.describe("at desk width with a mouse", () => {
  test.use({
    viewport: { width: 1400, height: 900 },
    deviceScaleFactor: 1,
    hasTouch: false,
    isMobile: false,
  });

  test("neither a focus nor a changed visible area moves anything", async ({
    page,
    sessions,
  }) => {
    const { keyboard, sheet, field, settle, standing } = await openDecision({
      page,
      sessions,
      press: "click",
    });
    const before = await standing();
    await field.click();
    await settle();
    expect(await standing()).toEqual(before);
    await keyboard.leaves({ height: 300, top: 0 });
    await settle();
    expect(await standing()).toEqual(before);
    await expect(sheet).not.toHaveAttribute("data-room");
  });
});

/* Fields outside a sheet. The message box and the terminal have their cases beside the keyboard's
   others. */
const OUTSIDE = [
  {
    what: "the search field",
    open: async (page: Page) => {
      const field = page.getByRole("searchbox", { name: "Search items" });
      await expect(field).toBeVisible();
      return field;
    },
  },
  {
    what: "the start form's first message",
    open: async (page: Page) => {
      await backToList(page);
      await page.locator("#start-open").tap();
      return page.locator("#start-prompt");
    },
  },
];
for (const { what, open } of OUTSIDE)
  test(`${what} is brought into sight above the keyboard, and no sheet is marked`, async ({
    page,
    sessions,
  }) => {
    const keyboard = await PhoneKeyboard.of(page);
    const { sid } = await sessions.add({ items: ITEMS });
    await page.clock.install();
    await page.goto(`/#${sid}`);
    const field = await open(page);
    await field.tap();
    await keyboard.leaves({ height: 500, top: 0 });
    await page.clock.runFor(SETTLED_MS);
    await expect(field).toBeFocused();
    const { top, bottom } = await keyboard.inVisibleArea(field);
    expect(top).toBeGreaterThanOrEqual(-0.5);
    expect(bottom).toBeLessThanOrEqual(500.5);
    await expect(page.locator("dialog[data-room]")).toHaveCount(0);
  });
