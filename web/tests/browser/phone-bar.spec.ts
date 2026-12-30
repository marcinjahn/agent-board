import type { Locator, Page } from "@playwright/test";

import { expectNoSidewaysScrolling, openPlan } from "./initiative";
import { messageButton } from "./message-button";
import {
  backButton,
  backToList,
  menuButton,
  openPlace,
  openSessionMenu,
  placeButton,
  sessionMenu,
} from "./navigation";
import { itemRows, openedSheet, shelves } from "./overview";
import { rectangleOf } from "./support/geometry";
import { expect, test } from "./support/test";
import { useWideFont } from "./support/wide-font";
import { giveTag } from "./tagged-sessions";

test.skip(({ isMobile }) => !isMobile, "the desk has no bar");

const SIZES = [
  { width: 375, height: 553 },
  { width: 667, height: 331 },
  { width: 412, height: 340 },
  { width: 360, height: 296 },
  { width: 320, height: 568 },
];

/** What is kept free under the bar of the places. */
const gapUnder = ({ height }: { height: number }) => (height <= 480 ? 4 : 12);

/* Whether a title fits the bar depends on the font, so these two leave no doubt: one is whole in
   any font, the other too long for two lines in any. The board cuts a title at 200 characters. */
const SHORT_TITLE = "Loans";
const LONG_TITLE =
  "Catalogue the donated atlases, repair the torn story books, renumber " +
  "every shelf of the reading room before the winter opening and write to " +
  "each volunteer about the new lending desk hours and returns";

test("the bar says that a session is idle, and that one has ended, with a square for the tag of the one that has one", async ({
  page,
  board,
  sessions,
}) => {
  const [idle, ended] = await sessions.addAll([{}, { ended: true }]);
  await giveTag(board, idle.sid, "teal");
  const label = page.locator("#bar-label");
  const square = page.locator("#phone-bar .tag-square");

  await page.goto(`/#${idle.sid}`);
  await expect(label).toHaveText("Idle");
  await expect(square).toHaveAccessibleName("tagged teal");
  const { bottom, left, right, top } = await rectangleOf(square);
  const name = await rectangleOf(page.locator("#bar-name"));
  expect(right, "the square's end").toBeLessThanOrEqual(name.left);
  expect(right - left, "the square's width").toBeCloseTo(10, 0);
  expect(top, "the square's upper edge").toBeGreaterThanOrEqual(name.top);
  expect(bottom, "the square's lower edge").toBeLessThanOrEqual(name.bottom);

  await page.goto(`/#${ended.sid}`);
  await expect(label).toHaveText("Ended");
  await expect(square).toHaveCount(0);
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

  await expect(places.locator("button")).toHaveText([/Inbox$/, "Control"]);
  await expect(items.locator(".count")).toHaveText(/^\d+$/);
  await expect(others).toHaveText("1");

  const top = await rectangleOf(bar);
  expect([top.left, top.top, top.right]).toEqual([0, 0, size.width]);
  const bottom = await rectangleOf(places);
  const gap = gapUnder(size);
  expect(bottom.bottom, "the places' end").toBeCloseTo(size.height - gap, 0);
  expect(bottom.height, "the places' height").toBeCloseTo(56, 0);
  expect(bottom.left, "clear of the left edge").toBeGreaterThanOrEqual(12);
  const message = await rectangleOf(messageButton(page));
  expect(message.right, "clear of the right edge").toBeLessThanOrEqual(
    size.width - 12,
  );
  expect(
    Math.abs(bottom.left + message.right - size.width) / 2,
    "how far the row of the places is off the middle",
  ).toBeLessThanOrEqual(1);
  await expectWhole(bar, [back, others, name, menuButton(page)]);
  await expectWhole(places, [items, items.locator(".count"), control]);
  for (const button of [items, control]) {
    const { width, height } = await rectangleOf(button);
    expect(width, `the width of ${button}`).toBeGreaterThanOrEqual(44);
    expect(height, `the height of ${button}`).toBeGreaterThanOrEqual(44);
  }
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
  await expectFloating(page, gap);
}

/** What the point hits: the bar of the places or its row, the pane or something in it, or
    neither. */
const hitAt = (page: Page, x: number, y: number) =>
  page.evaluate(
    ([x, y]) => {
      const hit = document.elementFromPoint(x, y);
      if (hit?.id === "places-bar") return "the bar";
      if (hit?.id === "places-row") return "the row";
      return hit?.closest("#page-pane") ? "the page" : (hit?.id ?? null);
    },
    [x, y],
  );

/** That the bar of the places and its row keep the presses that miss their buttons, leave the page
    those beside them, and that the last row scrolls clear of the bar. */
async function expectFloating(page: Page, gap: number): Promise<void> {
  const places = await rectangleOf(page.locator("#places-bar"));
  const items = await rectangleOf(placeButton(page, "items"));
  const middle = (places.top + places.bottom) / 2;
  const padding = { x: places.left + 2, y: middle };
  const strip = {
    x: (items.left + items.right) / 2,
    y: places.bottom + gap / 2,
  };
  expect(await hitAt(page, places.left - 6, middle), "beside").toBe("the page");
  for (const [name, { x, y }, kept] of [
    ["padding", padding, "the bar"],
    ["strip", strip, "the row"],
  ] as const) {
    expect(await hitAt(page, x, y), name).toBe(kept);
    await page.touchscreen.tap(x, y);
    await expect(openedSheet(page), `after a tap on the ${name}`).toBeHidden();
    await expect(placeButton(page, "items")).toHaveAttribute(
      "aria-current",
      "true",
    );
  }

  const pane = page.locator("#page-pane");
  await pane.evaluate((element) => (element.scrollTop = element.scrollHeight));
  const last = await rectangleOf(itemRows(page).last());
  expect(last.bottom, "the last row's end").toBeLessThanOrEqual(places.top - 8);
  await pane.evaluate((element) => (element.scrollTop = 0));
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
      /* The whole title above it can take the height of a low window. */
      await end.scrollIntoViewIfNeeded();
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

const linesOfName = (page: Page) =>
  page
    .locator("#bar-name")
    .evaluate(
      (element) =>
        element.clientHeight / parseFloat(getComputedStyle(element).lineHeight),
    );

test("a long title has two lines in the bar over the items and the initiative, and one over the terminal", async ({
  page,
  sessions,
  terminal,
}) => {
  const initiative = {
    name: "catalogue-migration",
    phases: [{ title: "Export the records", status: "in_progress" }],
  };
  const [short, long] = await sessions.addAll([
    { title: SHORT_TITLE, initiative },
    { title: LONG_TITLE.slice(0, 150).trim(), initiative },
  ]);
  const name = page.locator("#bar-name");
  const bar = page.locator("#phone-bar");
  const buttons = [backButton(page), menuButton(page)];
  const sizesOfButtons = async () => {
    const sizes = [];
    for (const button of buttons) {
      const { width, height } = await rectangleOf(button);
      sizes.push({ width, height });
    }
    return sizes;
  };
  const expectPaneAtBarsEnd = async () =>
    expect((await rectangleOf(page.locator("#page-pane"))).top).toBeCloseTo(
      (await rectangleOf(bar)).bottom,
      0,
    );

  for (const size of [
    { width: 320, height: 568 },
    { width: 375, height: 667 },
  ])
    await test.step(`${size.width}x${size.height}`, async () => {
      await page.setViewportSize(size);
      await page.goto(`/#${short.sid}`);
      await expect(name).toHaveText(short.title);
      expect(await linesOfName(page), "lines of a short title").toBe(1);
      expect((await rectangleOf(bar)).height, "the least height").toBe(48);
      await expectPaneAtBarsEnd();
      const sizes = await sizesOfButtons();

      await page.goto(`/#${long.sid}`);
      await expect(name).toHaveText(long.title);
      for (const place of ["items", "initiative"] as const) {
        await openPlace(page, place);
        expect(await linesOfName(page), `lines over ${place}`).toBe(2);
        expect((await rectangleOf(bar)).height).toBeGreaterThan(48);
        await expectWhole(bar, [...buttons, name]);
        await expectWordsWhole(page);
        await expectPaneAtBarsEnd();
        expect(await sizesOfButtons()).toEqual(sizes);
      }

      await openPlace(page, "control");
      await terminal.connected();
      await expect(name).toHaveCSS("text-overflow", "ellipsis");
      expect(await linesOfName(page), "lines over the terminal").toBe(1);
      expect(await overflows(name), "the name is cut").toBe(true);
      expect((await rectangleOf(bar)).height).toBe(48);
      await openPlace(page, "items");
    });
});

/** Where the words of a button are, one rectangle for each line of them. */
const linesOf = (button: Locator) =>
  button.evaluate((element) => {
    const words = [...element.childNodes].filter(
      (node) => node.nodeType === Node.TEXT_NODE,
    );
    return words.flatMap((node) => {
      const range = document.createRange();
      range.selectNodeContents(node);
      return [...range.getClientRects()].map(({ left, right }) => ({
        left,
        right,
      }));
    });
  });

test("three places share a narrow phone's width with the message button, their words whole also in a wide font", async ({
  page,
  sessions,
}) => {
  const { sid } = await sessions.add({
    items: Object.fromEntries(
      Array.from({ length: 120 }, (_, index) => [
        `loan-${index}`,
        { kind: "decision" as const, title: "How long?" },
      ]),
    ),
    initiative: {
      name: "catalogue-migration",
      phases: [{ title: "Export the records", status: "in_progress" }],
    },
  });
  await openPlan(page, sid);
  const places = page.locator("#places-bar");
  const buttons = (["items", "initiative", "control"] as const).map((place) =>
    placeButton(page, place),
  );

  await expect(places.locator("button")).toHaveText([
    /Inbox$/,
    "Initiative",
    "Control",
  ]);
  await expect(buttons[0].locator(".count")).toHaveText("120");

  for (const font of ["the page's font", "a wide font"]) {
    if (font === "a wide font") await useWideFont(page);
    for (const size of [
      { width: 320, height: 568 },
      { width: 360, height: 640 },
      { width: 375, height: 667 },
    ])
      await test.step(`${size.width}x${size.height} in ${font}`, async () => {
        await page.setViewportSize(size);
        await expect(places.locator("button")).toHaveCount(3);
        const bar = await rectangleOf(places);
        expect(bar.left, "clear of the left edge").toBeGreaterThanOrEqual(12);
        expect(bar.right, "clear of the right edge").toBeLessThanOrEqual(
          size.width - 12,
        );
        await expectWhole(places, buttons);
        await expectWhole(buttons[0], [buttons[0].locator(".count")]);

        const widths: number[] = [];
        let end = bar.left;
        for (const button of buttons) {
          const { left, right, width } = await rectangleOf(button);
          widths.push(width);
          expect(
            left,
            `${button} beside the one before`,
          ).toBeGreaterThanOrEqual(end - 0.5);
          end = right;
          expect(await overflows(button), `${button} is cut off`).toBe(false);
          const lines = await linesOf(button);
          expect(lines, `the lines of ${button}`).toHaveLength(1);
          expect(lines[0].left).toBeGreaterThanOrEqual(left);
          expect(lines[0].right).toBeLessThanOrEqual(right);
        }
        expect(Math.min(...widths), "the least width").toBeGreaterThanOrEqual(
          64,
        );
        expect(
          Math.max(...widths) - Math.min(...widths),
          "how far the widths differ",
        ).toBeLessThanOrEqual(0.5);
        const message = await rectangleOf(messageButton(page));
        expect(message.width, "the message button's width").toBeCloseTo(56, 0);
        expect(message.right, "clear of the right edge").toBeLessThanOrEqual(
          size.width - 12,
        );
        await expectNoSidewaysScrolling(page);
      });
  }
});

test("the bar of the places is blurred glass, and solid where more contrast is asked for", async ({
  page,
  sessions,
}) => {
  const { sid } = await sessions.add();
  await page.goto(`/#${sid}`);
  const places = page.locator("#places-bar");
  await expect(places).toHaveCSS("border-radius", "28px");
  await expect(places).toHaveCSS("backdrop-filter", /blur/);
  await expect(places).toHaveCSS("background-color", /^rgba\(/);

  await page.emulateMedia({ contrast: "more" });

  await expect(places).toHaveCSS("backdrop-filter", "none");
  await expect(places).toHaveCSS("background-color", /^rgb\(/);
});

/** How far the middle of the state's mark is below the middle of the words' first line, and how
    many lines the words have. */
const markAndWords = (page: Page) =>
  page.evaluate(() => {
    const middle = (id: string) => {
      const { top, height } = document
        .getElementById(id)!
        .getBoundingClientRect();
      return top + height / 2;
    };
    const label = document.getElementById("bar-label")!;
    const line = parseFloat(getComputedStyle(label).lineHeight);
    const { top, height } = label.getBoundingClientRect();
    return {
      lines: Math.round(height / line),
      off: middle("bar-mark") - (top + line / 2),
    };
  });

test("the state's mark stands level with the first line of the state's words", async ({
  page,
  board,
  sessions,
}) => {
  const [plain, refused] = await sessions.addAll([
    {},
    { turn: { state: "working", minutes: 1 } },
  ]);
  await board.request(`api/sessions/${refused.sid}/events`, {
    name: refused.sid,
    event: "StopFailure",
    at: new Date().toISOString(),
    errorKind: "oauth_org_not_allowed",
  });
  await page.setViewportSize({ width: 320, height: 568 });
  const label = page.locator("#bar-label");

  for (const [sid, words, wraps] of [
    [plain.sid, "Idle", false],
    [refused.sid, /^Stopped on an error: /, true],
  ] as const) {
    await page.goto(`/#${sid}`);
    await useWideFont(page);
    await expect(label).toHaveText(words);
    const measured = await markAndWords(page);
    expect(measured.lines > 1, `whether ${words} wraps`).toBe(wraps);
    expect(Math.abs(measured.off), `the mark beside ${words}`).toBeLessThan(1);
  }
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
