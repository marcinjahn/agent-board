import type { Locator, Page } from "@playwright/test";

import { openControl, runUntil } from "./control-view";
import {
  backToList,
  openPlace,
  openSessionMenu,
  placeButton,
} from "./navigation";
import { closeSheet, itemRows, openItem, rowOf, shelves } from "./overview";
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

/** Waits until the box has stood still for two frames. */
async function scrollSettled(box: Locator): Promise<void> {
  await expect
    .poll(async () => {
      const { top } = await scrollOf(box);
      await nextFrame(box.page());
      return (await scrollOf(box)).top - top;
    }, "the box stands still")
    .toBe(0);
}

test("on a phone the content scrolls under the bar, and the document has nothing to scroll", async ({
  page,
  sessions,
  terminal,
  isMobile,
}) => {
  test.skip(!isMobile, "at the desk the columns scroll");
  await answerAddresses(page, { wildcardConfigured: true });
  const { sid } = await sessions.add({
    items: shelves(),
    initiative: {
      name: "catalogue-migration",
      phases: [{ title: "Export the records", status: "in_progress" }],
    },
  });
  await page.goto(`/#${sid}`);
  const bar = page.locator("#phone-bar");
  const pane = page.locator("#page-pane");
  const warnings = page.locator("#board-warnings");
  const paneTop = async () => (await scrollOf(pane)).top;
  const leftToScroll = async () => {
    const { top, height, visibleHeight } = await scrollOf(pane);
    return height - visibleHeight - top;
  };
  await expect(rowOf(page, "shelf-01")).toBeVisible();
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
    .poll(leftToScroll, "what is left to scroll of the pane")
    .toBeLessThanOrEqual(1);
  expect(await paneTop(), "the pane is scrolled").toBeGreaterThan(0);
  expect((await documentOf(page)).top, "the document's scroll").toBe(0);
  expect(await rectangleOf(bar), "the bar's box").toEqual(place);
  await expect(itemRows(page).last()).toBeInViewport();
  await expect(warnings, "among the items").toBeHidden();

  await page.locator("#bar-name").click();
  await expect.poll(paneTop, "after a tap on the name").toBe(0);
  await page.keyboard.press("Control+End");
  await expect.poll(leftToScroll, "after Ctrl+End").toBeLessThanOrEqual(1);
  expect(await paneTop(), "after Ctrl+End").toBeGreaterThan(0);
  await page.keyboard.press("Control+Home");
  await expect.poll(paneTop, "after Ctrl+Home").toBe(0);

  await openPlace(page, "initiative");
  await expect(warnings, "under the initiative").toBeHidden();
  await openPlace(page, "control");
  await terminal.connected();
  await expect(warnings, "under the terminal").toBeHidden();

  await backToList(page);
  await expect(warnings).toContainText("The board listens on every network");
  await warnings.scrollIntoViewIfNeeded();
  const end = await rectangleOf(warnings);
  expect(end.top, "the warnings follow the list").toBeGreaterThanOrEqual(
    (await rectangleOf(page.locator("#tabs"))).bottom,
  );
  const padding = await pane.evaluate((element) =>
    parseFloat(getComputedStyle(element).paddingBottom),
  );
  await expect
    .poll(leftToScroll, "what is left under the warnings")
    .toBeLessThanOrEqual(1);
  expect(
    (await rectangleOf(pane)).bottom - padding - end.bottom,
    "the warnings are inside the pane",
  ).toBeGreaterThanOrEqual(-1);
});

test("at the desk the Overview pane scrolls and not the document, and the open settings hold it", async ({
  page,
  sessions,
  isMobile,
}) => {
  test.skip(isMobile, "a phone has no panes");
  await page.setViewportSize({ width: 1000, height: 700 });
  const { sid } = await sessions.add({ items: shelves() });
  await page.goto(`/#${sid}`);
  await expect(rowOf(page, "shelf-01")).toBeVisible();
  /* With the Control view closed the Overview reaches past where the settings open. */
  await page.locator("#terminal-close").click();
  const whole = await documentOf(page);
  expect(whole.height).toBeLessThanOrEqual(whole.visibleHeight);
  const pane = page.locator("#main-scroll");
  const paneTop = async () => (await scrollOf(pane)).top;
  const { right } = await rectangleOf(pane);
  const overOverview = { x: right - 40, y: 350 };
  await page.mouse.move(overOverview.x, overOverview.y);
  await page.mouse.wheel(0, 100);
  await expect.poll(paneTop, "without the settings").toBeGreaterThan(0);
  await scrollSettled(pane);
  await openSettings(page, isMobile);
  await expect(settingsSheet(page)).toBeVisible();
  const top = await paneTop();

  await page.mouse.move(overOverview.x, overOverview.y);
  await page.mouse.wheel(0, 300);
  await nextFrame(page);

  expect(await paneTop(), "while the settings are open").toBe(top);

  await page.keyboard.press("Escape");
  await expect(settingsSheet(page)).toBeHidden();
  await expect(settingsButton(page)).toBeFocused();
  await page.mouse.wheel(0, 300);

  await expect.poll(paneTop, "once they are closed").toBeGreaterThan(top);
  expect((await documentOf(page)).top, "the document's scroll").toBe(0);
});

test("in a window as narrow as a phone the scroll keys and the wheel over the bar scroll the pane, but not under the menu", async ({
  page,
  sessions,
  isMobile,
}) => {
  test.skip(isMobile, "a phone has neither keys nor a wheel");
  await page.setViewportSize({ width: 600, height: 800 });
  const { sid } = await sessions.add({ items: shelves(40) });
  await page.goto(`/#${sid}`);
  await expect(page.locator(".wrap")).toHaveAttribute(
    "data-arrangement",
    "phone",
  );
  await expect(rowOf(page, "shelf-01")).toBeVisible();
  const paneTop = async () => (await scrollOf(page.locator("#page-pane"))).top;
  const bodyHasFocus = () =>
    page.evaluate(() => document.activeElement === document.body);
  const bar = await rectangleOf(page.locator("#phone-bar"));
  await page.mouse.move(300, (bar.top + bar.bottom) / 2);
  expect(await paneTop()).toBe(0);
  expect(await bodyHasFocus()).toBe(true);

  await page.keyboard.press("PageDown");
  await expect.poll(paneTop, "after the key").toBeGreaterThan(0);
  const afterKey = await paneTop();
  await page.mouse.wheel(0, 100);
  await expect.poll(paneTop, "after the wheel").toBe(afterKey + 100);

  const items = placeButton(page, "items");
  await items.click();
  await expect(items).toBeFocused();
  const pressed = await paneTop();
  await page.keyboard.press("PageDown");
  await expect
    .poll(paneTop, "after the key on a button of the bar")
    .toBeGreaterThan(pressed);
  const beforeSpace = await paneTop();
  await page.keyboard.press("Space");
  await nextFrame(page);
  expect(await paneTop(), "after Space on the button").toBe(beforeSpace);

  await openSessionMenu(page);
  await page.evaluate(() => (document.activeElement as HTMLElement).blur());
  expect(await bodyHasFocus()).toBe(true);
  const covered = await paneTop();
  await page.keyboard.press("PageDown");
  await page.mouse.wheel(0, 100);
  await nextFrame(page);
  expect(await paneTop(), "under the menu").toBe(covered);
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
  const selection = (words: Locator) =>
    words.first().evaluate((element) => getComputedStyle(element).userSelect);

  for (const pressed of [
    "#control-menu",
    "#phone-bar",
    "#places-bar",
    "#finished-items-toggle",
    '#main-items [data-item="count-shelves"]',
  ])
    expect(await selection(page.locator(pressed)), pressed).toBe("none");

  const expectSelectable = async (item: string, texts: string[]) => {
    const sheet = await openItem(page, item);
    for (const text of texts)
      expect(await selection(sheet.getByText(text)), text).not.toBe("none");
    await closeSheet(page);
  };
  await expectSelectable("count-shelves", [
    "Count the shelves",
    "The stock list is a month old.",
    "stock count --room reading",
  ]);
  await expectSelectable("count-report", [
    "Two shelves of the reading room are empty.",
  ]);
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
     above them. With a mouse they follow the terminal, and a margin of 8px is kept under them,
     over the bar of the places. */
  let room: number;
  if (isMobile) {
    const inputs = await rectangleOf(page.locator(".control-input"));
    room = inputs.top - box.top - edges;
  } else {
    const live = await rectangleOf(page.locator("#control-live"));
    const scrolled = (await scrollOf(page.locator("#page-pane"))).top;
    const under = live.bottom - box.bottom + 8;
    const places = await rectangleOf(page.locator("#places-bar"));
    room = places.top - (box.top + scrolled) - under - edges;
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
