import type { Page } from "@playwright/test";

import { openControl, runUntil } from "./control-view";
import { itemRows, rowOf, shelves } from "./overview";
import {
  answerAddresses,
  openSettings,
  settingsButton,
  settingsSheet,
} from "./settings";
import { rectangleOf, scrollOf } from "./support/geometry";
import { expect, test } from "./support/test";

const documentOf = (page: Page) => scrollOf(page.locator("html"));

/** Lets the browser act on the input it has been given. */
const nextFrame = (page: Page) =>
  page.evaluate(
    () =>
      new Promise<void>((resolve) =>
        requestAnimationFrame(() => requestAnimationFrame(() => resolve())),
      ),
  );

test("on a phone the content scrolls under the bar, and the document has nothing to scroll", async ({
  page,
  sessions,
  isMobile,
}) => {
  test.skip(!isMobile, "at the desk the columns scroll");
  await answerAddresses(page, { wildcardConfigured: true });
  const { sid } = await sessions.add({ items: shelves() });
  await page.goto(`/#${sid}`);
  const bar = page.locator("#phone-bar");
  const pane = page.locator("#page-pane");
  const warnings = page.locator("#board-warnings");
  await expect(rowOf(page, "shelf-01")).toBeVisible();
  await expect(warnings).toContainText("The board listens on every network");
  const place = await rectangleOf(bar);
  expect(place.top).toBe(0);
  const whole = await documentOf(page);
  expect(whole.height, "the document's height").toBeLessThanOrEqual(
    whole.visibleHeight,
  );

  const { width, height } = page.viewportSize()!;
  await page.mouse.move(width / 2, height / 2);
  await page.mouse.wheel(0, 100_000);

  await expect
    .poll(async () => {
      const { top, height, visibleHeight } = await scrollOf(pane);
      return height - visibleHeight - top;
    }, "what is left to scroll of the pane")
    .toBeLessThanOrEqual(1);
  expect((await scrollOf(pane)).top, "the pane is scrolled").toBeGreaterThan(0);
  expect((await documentOf(page)).top, "the document's scroll").toBe(0);
  expect(await rectangleOf(bar), "the bar's box").toEqual(place);

  await expect(warnings).toBeInViewport();
  const end = await rectangleOf(warnings);
  const last = await rectangleOf(itemRows(page).last());
  expect(end.top, "the warnings follow the lists").toBeGreaterThanOrEqual(
    last.bottom,
  );
  const padding = await pane.evaluate((element) =>
    parseFloat(getComputedStyle(element).paddingBottom),
  );
  expect(
    Math.abs((await rectangleOf(pane)).bottom - padding - end.bottom),
    "how far the warnings stand from the pane's end",
  ).toBeLessThanOrEqual(1);
});

test("in a narrow window the document scrolls, and the open settings hold it", async ({
  page,
  sessions,
  isMobile,
}) => {
  test.skip(isMobile, "a phone's document never scrolls");
  await page.setViewportSize({ width: 1000, height: 700 });
  const { sid } = await sessions.add({ items: shelves() });
  await page.goto(`/#${sid}`);
  await expect(page.locator(".wrap")).toHaveAttribute(
    "data-arrangement",
    "narrow",
  );
  await expect(rowOf(page, "shelf-01")).toBeVisible();
  const whole = await documentOf(page);
  expect(whole.height).toBeGreaterThan(whole.visibleHeight);
  await openSettings(page, isMobile);
  await expect(settingsSheet(page)).toBeVisible();
  const { top } = await documentOf(page);

  /* The dimmed page, well beside the panel. */
  await page.mouse.move(20, 350);
  await page.mouse.wheel(0, 300);
  await nextFrame(page);

  expect((await documentOf(page)).top, "while the settings are open").toBe(top);

  await page.keyboard.press("Escape");
  await expect(settingsSheet(page)).toBeHidden();
  await expect(settingsButton(page)).toBeFocused();
  await page.mouse.wheel(0, 300);

  await expect
    .poll(async () => (await documentOf(page)).top, "once they are closed")
    .toBeGreaterThan(top);
});

test("a long press selects the words that are read, not what is pressed as a whole", async ({
  page,
  sessions,
  isMobile,
}) => {
  test.skip(!isMobile, "a mouse selects any of the page's words");
  const { sid } = await sessions.add({
    items: {
      "count-shelves": {
        kind: "action",
        title: "Count the shelves",
        why: "The stock list is a month old.",
        commands: [{ text: "stock count --room reading" }],
      },
      "count-report": {
        kind: "report",
        title: "The shelves were counted",
        body: "Two shelves of the reading room are empty.",
      },
      "count-done": {
        kind: "action",
        title: "Print the labels",
        status: "done",
      },
    },
  });
  await page.goto(`/#${sid}`);
  const selection = (selector: string) =>
    page
      .locator(selector)
      .first()
      .evaluate((element) => getComputedStyle(element).userSelect);

  for (const pressed of [
    "#control-menu",
    "#phone-bar",
    ".view.finished summary",
  ])
    expect(await selection(pressed), pressed).toBe("none");
  for (const read of [
    '#main-items [data-item="count-shelves"] .title',
    '#main-items [data-item="count-shelves"] .why',
    '#main-items [data-item="count-shelves"] .cmd pre',
    '#main-items [data-item="count-report"] .report-text',
  ])
    expect(await selection(read), read).not.toBe("none");
});

test("the terminal asks for the rows that the room between the bar and the inputs holds", async ({
  page,
  sessions,
  terminal,
  isMobile,
}) => {
  /* The other project keeps its mouse and takes the arrangement of a phone. */
  if (!isMobile) await page.setViewportSize({ width: 600, height: 800 });
  const { sid } = await sessions.add();
  await openControl(page, terminal, sid);
  const { rows } = terminal.frames("fit").at(-1)!;
  const drawn = page.locator("#terminal-frame .xterm-rows > div");
  await runUntil(
    page,
    "the terminal has the size asked for",
    async () => (await drawn.count()) === rows,
  );
  await page.clock.runFor(1000);

  const line = (await rectangleOf(drawn.first())).height;
  const bar = await rectangleOf(page.locator("#phone-bar"));
  const frame = page.locator("#terminal-frame");
  const box = await rectangleOf(frame);
  const edges = await frame.evaluate((element: HTMLElement) => {
    const style = getComputedStyle(element);
    return (
      element.offsetHeight -
      element.clientHeight +
      parseFloat(style.paddingTop) +
      parseFloat(style.paddingBottom)
    );
  });
  /* By touch the inputs stand at the lower end of what is seen, and the terminal has what is
     above them. With a mouse they follow the terminal, and a margin of 8px is kept under them. */
  let room: number;
  if (isMobile) {
    const inputs = await rectangleOf(page.locator(".control-input"));
    room = inputs.top - box.top - edges;
  } else {
    const live = await rectangleOf(page.locator("#control-live"));
    const scrolled = (await scrollOf(page.locator("#page-pane"))).top;
    const under = live.bottom - box.bottom + 8;
    room = page.viewportSize()!.height - (box.top + scrolled) - under - edges;
  }

  expect(box.top, "the terminal is under the bar").toBeGreaterThanOrEqual(
    bar.bottom - 0.5,
  );
  expect(Number(rows) * line, "the rows fit").toBeLessThanOrEqual(room + 0.5);
  expect(
    (Number(rows) + 1) * line,
    "one more row would not fit",
  ).toBeGreaterThan(room - 1);
});
