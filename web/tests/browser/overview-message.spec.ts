/* The message box at the foot of the Overview. Its session and what the server says of a message are
   stand-ins, so nothing is typed into any session. */

import type { Locator, Page } from "@playwright/test";

import { BoardReplies, changeSession } from "./board-replies";
import { leaveControl, openControl, returnToControl } from "./control-view";
import {
  closeMessageBox,
  expectBoxClosed,
  messageButton,
  openMessageBox,
} from "./message-button";
import {
  expectNoLines,
  expectNoLinesInRow,
  expectOneRow,
  expectShapes,
  expectSideEdges,
  fillOf,
  messageRow,
} from "./message-row";
import {
  backToList,
  closeSessionMenu,
  openPlace,
  openSessionMenu,
  placeButton,
  sessionMenu,
} from "./navigation";
import {
  closeSheet,
  endOfLists,
  itemRows,
  listsScroller,
  openedSheet,
  overviewFoot,
  rowOf,
  scrollRowTo,
  shelves,
} from "./overview";
import { PhoneKeyboard } from "./phone-keyboard";
import { StandInDelivery } from "./stand-in-delivery";
import { standInForClipboard } from "./support/clipboard";
import { computedColour } from "./support/colours";
import { rectangleOf, scrollOf } from "./support/geometry";
import { suiteFont } from "./support/suite-font";
import { expect, test } from "./support/test";

/* Past every settle time of the page. */
const SETTLED_MS = 1000;

const MANY_LINES = Array.from(
  { length: 14 },
  (_, index) => `Shelf ${index + 1} is labelled.`,
).join("\n");

const INITIATIVE = {
  name: "catalogue-migration",
  phases: [{ title: "Export the records", status: "in_progress" }],
};

const boxIn = (page: Page, place: "overview" | "control") =>
  page.locator(`.message-box[data-place="${place}"]`);
const fieldIn = (page: Page, place: "overview" | "control") =>
  boxIn(page, place).locator(".message-text");
const boxesInSight = (page: Page) => page.locator(".message-box:visible");
const sendButton = (page: Page) =>
  boxIn(page, "overview").locator(".message-send");

/** Closes Control at the desk, where the Overview has a box only without it. */
async function showOverviewAlone(page: Page, isMobile: boolean) {
  if (!isMobile) await page.locator("#terminal-close").click();
  await expect(boxIn(page, "control")).toBeHidden();
}

/** That the list of the messages sent cuts nothing of the line's buttons, which stand 8 px under its
 * words. */
async function expectWholeButtons(line: Locator) {
  const { cut, gap } = await line.evaluate((element) => {
    /* A button's border is a shadow around its box. */
    const border = 1;
    const list = element.closest("ul")!.getBoundingClientRect();
    const actions = element.querySelector(".sent-message-actions")!;
    const buttons = [...actions.querySelectorAll("button")];
    const words = [...element.children].filter((part) => part !== actions);
    return {
      cut: buttons
        .filter((button) => {
          const { left, top, right, bottom } = button.getBoundingClientRect();
          return (
            left - border < list.left ||
            top - border < list.top ||
            right + border > list.right ||
            bottom + border > list.bottom
          );
        })
        .map((button) => button.textContent),
      gap:
        Math.min(
          ...buttons.map((button) => button.getBoundingClientRect().top),
        ) -
        Math.max(...words.map((part) => part.getBoundingClientRect().bottom)),
    };
  });
  expect.soft(cut, "buttons that the list cuts").toEqual([]);
  expect.soft(gap, "between the words and the buttons").toBeCloseTo(8, 0);
}

/** On how many lines the words of the element's own text stand. */
const linesOfText = (of: Locator) =>
  of.evaluate((element) => {
    const tops = [...element.childNodes]
      .filter((node) => node instanceof Text && node.data.trim())
      .flatMap((node) => {
        const range = document.createRange();
        range.selectNodeContents(node);
        return [...range.getClientRects()].map(({ top }) => Math.round(top));
      });
    return new Set(tops).size;
  });

async function expectAboveKeyboard(page: Page, keyboard: PhoneKeyboard) {
  const foot = await keyboard.inVisibleArea(overviewFoot(page));
  expect(
    Math.abs(foot.bottom - foot.areaHeight),
    "how far the foot is from the keyboard",
  ).toBeLessThanOrEqual(1);
  const field = await keyboard.inVisibleArea(fieldIn(page, "overview"));
  expect(field.top, "the field's top").toBeGreaterThanOrEqual(0);
  expect(field.bottom, "the field's end").toBeLessThanOrEqual(foot.areaHeight);
}

/** That the last line of the text, where the caret is, stands inside the field. */
async function expectEndOfTextInSight(field: Locator) {
  const { below, grown } = await field.evaluate((element) => ({
    below: element.scrollHeight - element.scrollTop - element.clientHeight,
    grown: element.clientHeight,
  }));
  expect(grown, "the field has grown").toBeGreaterThan(44);
  expect(below, "what is hidden below the caret's line").toBeLessThan(10);
}

/** Types in the box above the keyboard and leaves it, and expects the row to stand still. */
async function typeAboveKeyboard(
  page: Page,
  keyboard: PhoneKeyboard,
  { row, areas }: { row: Locator; areas: { height: number; top: number }[] },
) {
  const field = fieldIn(page, "overview");
  const { top } = await rectangleOf(row);
  const { height } = await rectangleOf(field);
  const expectRowStill = async (when: string) =>
    expect(
      Math.abs((await rectangleOf(row)).top - top),
      `how far the row has moved ${when}`,
    ).toBeLessThanOrEqual(1);

  await field.tap();
  await keyboard.leaves(areas[0]);
  await page.clock.runFor(SETTLED_MS);
  await expectAboveKeyboard(page, keyboard);
  await expectRowStill("with the keyboard");

  await field.fill(MANY_LINES);
  await keyboard.slides(areas.slice(1), 60);
  await page.clock.runFor(SETTLED_MS);
  await expectAboveKeyboard(page, keyboard);
  await expectEndOfTextInSight(field);
  await expectRowStill("with a long text");
  expect(
    (await rectangleOf(row)).bottom,
    "the row's end above the foot",
  ).toBeLessThanOrEqual((await rectangleOf(overviewFoot(page))).top);

  await field.blur();
  await keyboard.closes();
  await page.clock.runFor(SETTLED_MS);
  await expect(field).toHaveValue(MANY_LINES);
  expect((await rectangleOf(field)).height, "one line again").toBeCloseTo(
    height,
    0,
  );
  await expectRowStill("after the keyboard");
}

test.describe("in the phone's arrangement", () => {
  test.skip(({ isMobile }) => !isMobile, "a phone has one view at a time");

  for (const { viewport, areas } of [
    {
      viewport: { width: 375, height: 667 },
      areas: [
        { height: 420, top: 0 },
        { height: 380, top: 0 },
      ],
    },
    {
      viewport: { width: 744, height: 1133 },
      areas: [
        { height: 800, top: 0 },
        { height: 740, top: 0 },
      ],
    },
  ])
    test.describe(`${viewport.width}x${viewport.height}`, () => {
      test.use({ viewport });

      test("the box stands in the row's place, and on the keyboard while it is typed in", async ({
        page,
        sessions,
      }) => {
        const keyboard = await PhoneKeyboard.of(page);
        const { sid } = await sessions.add({ items: shelves(30) });
        await StandInDelivery.to(page, sid);
        await page.clock.install();
        await page.goto(`/#${sid}`);
        const foot = overviewFoot(page);
        const places = page.locator("#places-bar");
        const expectInRow = async () => {
          const bar = await rectangleOf(places);
          const box = await rectangleOf(foot);
          expect(box.height, "as high as the bar").toBeCloseTo(bar.height, 0);
          expect(box.bottom, "on the bar's lower edge").toBeCloseTo(
            bar.bottom,
            0,
          );
        };

        await openMessageBox(page);
        const idle = await rectangleOf(fieldIn(page, "overview"));
        expect(idle.height, "one line").toBeCloseTo(44, 0);
        await expectInRow();

        const row = rowOf(page, "shelf-10");
        await scrollRowTo(page.locator("#page-pane"), row, 100);
        await typeAboveKeyboard(page, keyboard, { row, areas });
        await expectInRow();

        await closeMessageBox(page);
        const search = page.getByRole("searchbox", { name: "Search items" });
        await search.tap();
        await keyboard.leaves(areas[0]);
        await page.clock.runFor(SETTLED_MS);
        await expect(page.locator("#places-row")).toBeHidden();
        await expect(foot).toHaveCSS("opacity", "0");
        await search.blur();
        await keyboard.closes();
        await page.clock.runFor(SETTLED_MS);
        await expect(places).toBeVisible();
      });

      test("the open box stands centred over the list, whose end stays clear of the row, with a field and without", async ({
        page,
        sessions,
      }) => {
        const { sid } = await sessions.add({ items: shelves(40) });
        const delivery = await StandInDelivery.to(page, sid);
        await page.clock.install();
        await page.goto(`/#${sid}`);
        const foot = overviewFoot(page);
        const pane = page.locator("#page-pane");
        const expectOpenBox = async (content: Locator) => {
          await openMessageBox(page);
          await expect(content).toBeVisible();
          const { left, right, width } = await rectangleOf(foot);
          expect
            .soft(width, "the box's width")
            .toBeCloseTo(Math.min(680, viewport.width - 24), 0);
          expect
            .soft(left, "the left edge")
            .toBeCloseTo(viewport.width - right, 0);

          await pane.evaluate(
            (element) => (element.scrollTop = element.scrollHeight),
          );
          const gap =
            (await rectangleOf(page.locator("#places-row"))).top -
            (await rectangleOf(itemRows(page).last())).bottom;
          expect.soft(gap, "over the row at the end").toBeGreaterThan(0);
          expect.soft(gap, "over the row at the end").toBeLessThanOrEqual(32);
        };

        await expectOpenBox(boxIn(page, "overview"));
        await closeMessageBox(page);
        await delivery.stopsTaking();
        const line = foot.locator(".overview-foot-line");
        await expectOpenBox(line);
        /* Beside the two buttons a narrow phone leaves the line half of its width. */
        if (suiteFont() === undefined) {
          expect
            .soft(await linesOfText(line), "the line's lines")
            .toBe(viewport.width === 375 ? 2 : 1);
          expect
            .soft((await rectangleOf(foot)).height, "as high as the row")
            .toBeCloseTo(56, 0);
        }
      });
    });

  test("the box opens in the items and the initiative alone, and no terminal is resized for its keyboard", async ({
    page,
    sessions,
    terminal,
  }) => {
    const keyboard = await PhoneKeyboard.of(page);
    const { sid } = await sessions.add({
      items: shelves(),
      initiative: INITIATIVE,
    });
    await StandInDelivery.to(page, sid);
    await openControl(page, terminal, sid);
    await expect(boxesInSight(page)).toHaveCount(1);
    await expect(boxIn(page, "control")).toBeVisible();

    for (const place of ["initiative", "items"] as const) {
      await openPlace(page, place);
      await expectBoxClosed(page);
      await openMessageBox(page);
      await expect(boxIn(page, "overview")).toBeVisible();
      await expect(boxesInSight(page)).toHaveCount(1);
      await closeMessageBox(page);
    }

    await page.clock.runFor(SETTLED_MS);
    const fits = terminal.frames("fit").length;
    await openMessageBox(page);
    await fieldIn(page, "overview").tap();
    await keyboard.leaves({ height: 480, top: 0 });
    await page.clock.runFor(SETTLED_MS);
    await expectAboveKeyboard(page, keyboard);
    expect(terminal.frames("fit")).toHaveLength(fits);

    await fieldIn(page, "overview").blur();
    await keyboard.closes();
    await page.clock.runFor(SETTLED_MS);
    await closeMessageBox(page);
    await backToList(page);
    await expect(overviewFoot(page)).toBeHidden();
    await expect(boxesInSight(page)).toHaveCount(0);

    await page.locator("#settings-open").tap();
    await expect(page.locator("#settings")).toBeVisible();
    await expect(boxesInSight(page)).toHaveCount(0);
    await page.keyboard.press("Escape");
    await expect(page.locator("#settings")).toBeHidden();
    await page.locator("#start-open").tap();
    await expect(page.locator("#start-panel")).toBeVisible();
    await expect(boxesInSight(page)).toHaveCount(0);
  });

  test("a sheet covers the row of the places and closes the box, and the row of a tapped notification lands above the places", async ({
    page,
    sessions,
  }) => {
    const { sid } = await sessions.add({ items: shelves() });
    await StandInDelivery.to(page, sid);
    await page.goto(`/#${sid}/item/shelf-12`);
    const row = rowOf(page, "shelf-12");
    await expect(row).toHaveAttribute("data-landed", "");
    await expect(openedSheet(page)).toBeVisible();

    const places = page.locator("#places-bar");
    const { left, right, top, bottom } = await rectangleOf(places);
    const middle = { x: (left + right) / 2, y: (top + bottom) / 2 };
    const sheetIsHit = () =>
      openedSheet(page).evaluate(
        (sheet, { x, y }) => sheet.contains(document.elementFromPoint(x, y)),
        middle,
      );
    await expect.poll(sheetIsHit).toBe(true);

    await closeSheet(page);
    expect(await sheetIsHit()).toBe(false);
    const landed = await rectangleOf(row);
    expect(landed.top, "the row's top").toBeGreaterThanOrEqual(
      (await rectangleOf(page.locator("#phone-bar"))).bottom,
    );
    expect(landed.bottom, "the row's end").toBeLessThanOrEqual(
      (await rectangleOf(places)).top,
    );

    await openMessageBox(page);
    /* A tap would only close the box. */
    await row.dispatchEvent("click");
    await expect.poll(sheetIsHit).toBe(true);
    await expect(messageButton(page)).toHaveAttribute("aria-expanded", "false");
  });
});

test.describe("on a tablet with panes", () => {
  test.skip(({ isMobile }) => isMobile, "a phone has one view at a time");
  test.use({ viewport: { width: 1133, height: 744 }, hasTouch: true });

  test("with Control closed the box stands on the keyboard, and what is read stays in its place", async ({
    page,
    sessions,
    terminal,
  }) => {
    const keyboard = await PhoneKeyboard.of(page);
    const { sid } = await sessions.add({ items: shelves(30) });
    await StandInDelivery.to(page, sid);
    await page.clock.install();
    await page.goto(`/#${sid}`);
    await terminal.connected();
    await showOverviewAlone(page, false);
    await expect(boxIn(page, "overview")).toBeVisible();
    await page.clock.runFor(SETTLED_MS);

    const row = rowOf(page, "shelf-10");
    await scrollRowTo(page.locator("#main-scroll"), row, 200);
    await typeAboveKeyboard(page, keyboard, {
      row,
      areas: [
        { height: 520, top: 0 },
        { height: 480, top: 0 },
      ],
    });
  });
});

test.describe("at a desk", () => {
  test.skip(({ isMobile }) => isMobile, "a phone has no keys");
  test.use({ viewport: { width: 1400, height: 900 } });

  test("one box is in sight with Control open and closed, with the same draft, and it keeps every key", async ({
    page,
    sessions,
    terminal,
  }) => {
    const { sid } = await sessions.add({ items: shelves() });
    await StandInDelivery.to(page, sid);
    await page.goto(`/#${sid}`);
    await terminal.connected();
    const field = fieldIn(page, "overview");
    await expect(boxesInSight(page)).toHaveCount(1);
    await fieldIn(page, "control").fill("Label shelf 3 first. ");

    await leaveControl(page, false);
    await expect(boxesInSight(page)).toHaveCount(1);
    await expect(field).toHaveValue("Label shelf 3 first. ");
    const { width } = await rectangleOf(boxIn(page, "overview"));
    expect(width, "the box's width").toBeLessThanOrEqual(760);

    const row = rowOf(page, "shelf-02");
    await row.focus();
    await page.keyboard.press("m");
    await expect(field).toBeFocused();
    await page.keyboard.press("Control+End");
    await page.keyboard.type("jkhl/ 123n?[]m");
    const draft = "Label shelf 3 first. jkhl/ 123n?[]m";
    await expect(field).toHaveValue(draft);
    for (const key of ["ArrowUp", "ArrowDown", "ArrowLeft", "ArrowRight"])
      await page.keyboard.press(key);
    await expect(field).toBeFocused();
    await expect(page.locator("#shortcuts")).toBeHidden();
    await expect(page.locator("#start-panel")).toBeHidden();
    await expect(boxIn(page, "control")).toBeHidden();

    await page.keyboard.press("Escape");
    await expect(field).not.toBeFocused();
    await expect(field).toHaveValue(draft);

    await returnToControl(page, false);
    await expect(boxesInSight(page)).toHaveCount(1);
    await expect(fieldIn(page, "control")).toHaveValue(draft);
  });

  test("the wheel over the foot scrolls the lists, and a long text in the field first", async ({
    page,
    sessions,
  }) => {
    const { sid } = await sessions.add({ items: shelves(30) });
    await StandInDelivery.to(page, sid);
    await page.goto(`/#${sid}`);
    await showOverviewAlone(page, false);
    const field = fieldIn(page, "overview");
    const scrolled = (of: Locator) =>
      of.evaluate((element) => element.scrollTop);
    const lists = page.locator("#main-scroll");

    await field.hover();
    await page.mouse.wheel(0, 200);
    await expect.poll(() => scrolled(lists)).toBe(200);

    await field.fill(Array(4).fill(MANY_LINES).join("\n"));
    await field.evaluate((element) => (element.scrollTop = 0));
    await field.hover();
    await page.mouse.wheel(0, 60);
    await expect.poll(() => scrolled(field)).toBeGreaterThan(0);
    expect(await scrolled(lists)).toBe(200);
  });

  test("the box resizes no terminal, lies under the menu and the settings, and clear of the start form", async ({
    page,
    sessions,
    terminal,
  }) => {
    await page.setViewportSize({ width: 1400, height: 420 });
    const { sid } = await sessions.add({ items: shelves() });
    await StandInDelivery.to(page, sid);
    await page.clock.install();
    await page.goto(`/#${sid}`);
    await terminal.connected();
    await showOverviewAlone(page, false);
    await page.clock.runFor(SETTLED_MS);

    const fits = terminal.frames("fit").length;
    const field = fieldIn(page, "overview");
    const { height } = await rectangleOf(field);
    await field.fill(MANY_LINES);
    expect((await rectangleOf(field)).height).toBeGreaterThan(height);
    await page.clock.runFor(SETTLED_MS);
    expect(terminal.frames("fit")).toHaveLength(fits);

    /* Whether something of `panel` lies over the foot, and nothing of the foot over it. */
    const expectOver = async (panel: Locator) => {
      const of = await rectangleOf(panel);
      const foot = await rectangleOf(overviewFoot(page));
      const shared = {
        x: (Math.max(of.left, foot.left) + Math.min(of.right, foot.right)) / 2,
        y: (Math.max(of.top, foot.top) + Math.min(of.bottom, foot.bottom)) / 2,
      };
      expect(of.bottom, "it reaches the foot").toBeGreaterThan(foot.top);
      expect(
        await panel.evaluate(
          (element, { x, y }) =>
            element.contains(document.elementFromPoint(x, y)),
          shared,
        ),
      ).toBe(true);
    };
    await openSessionMenu(page);
    await expectOver(sessionMenu(page));
    await closeSessionMenu(page);

    await page.locator("#settings-open").click();
    await expectOver(page.locator("#settings"));
    await page.keyboard.press("Escape");
    await expect(page.locator("#settings")).toBeHidden();

    /* Without a terminal beside it the form stands among what scrolls. */
    await page.locator("#start-open").click();
    const submit = page.locator("#start-submit");
    await expect(submit).toBeVisible();
    await submit.evaluate((button) => button.scrollIntoView({ block: "end" }));
    expect(
      (await rectangleOf(submit)).bottom,
      "the end of the form's button above the foot",
    ).toBeLessThanOrEqual((await rectangleOf(overviewFoot(page))).top);
  });
});

test("what stands in the foot no more leaves the rows in their place and no gap behind", async ({
  page,
  sessions,
  isMobile,
}, { project }) => {
  test.skip(
    isMobile,
    "a phone's box stands over the list, which leaves it none",
  );
  const { sid } = await sessions.add({ items: shelves() });
  const delivery = await StandInDelivery.to(page, sid);
  await page.goto(`/#${sid}`);
  await showOverviewAlone(page, isMobile);
  const foot = overviewFoot(page);
  const scroller = listsScroller(page, project.name);
  const last = itemRows(page).last();
  const toEnd = () =>
    scroller.evaluate((element) => (element.scrollTop = element.scrollHeight));
  const gap = async () =>
    (await rectangleOf(foot)).top - (await rectangleOf(last)).bottom;

  await expect(boxIn(page, "overview")).toBeVisible();
  await toEnd();
  const kept = await gap();

  delivery.refusal = "The session is busy.";
  await fieldIn(page, "overview").fill("Count them again, please.");
  await sendButton(page).click();
  await fieldIn(page, "overview").blur();
  await expect(foot).toContainText("Could not deliver.");
  await expect
    .poll(async () => {
      await toEnd();
      return Math.abs((await gap()) - kept);
    })
    .toBeLessThanOrEqual(1);

  const { top } = await rectangleOf(last);
  const { height } = await rectangleOf(foot);
  await foot.getByRole("button", { name: "Discard" }).click();
  await expect
    .poll(async () => (await rectangleOf(foot)).height)
    .toBeLessThan(height);
  expect(
    Math.abs((await rectangleOf(last)).top - top),
    "how far the row has moved",
  ).toBeLessThanOrEqual(1);

  const room = () => scroller.evaluate((element) => element.scrollHeight);
  const before = await room();
  const given = height - (await rectangleOf(foot)).height;
  await scroller.evaluate((element) => element.scrollBy(0, -300));
  await expect
    .poll(async () => Math.abs(before - (await room()) - given))
    .toBeLessThanOrEqual(1);
  await toEnd();
  expect(Math.abs((await gap()) - kept)).toBeLessThanOrEqual(1);
});

test("a phone's box gains and loses lines without moving the list or changing its room", async ({
  page,
  sessions,
  isMobile,
}) => {
  test.skip(!isMobile, "the phone's arrangement only");
  const { sid } = await sessions.add({ items: shelves() });
  const delivery = await StandInDelivery.to(page, sid);
  await page.goto(`/#${sid}`);
  await openMessageBox(page);
  const foot = overviewFoot(page);
  const standing = async () => ({
    top: (await rectangleOf(itemRows(page).last())).top,
    room: await page
      .locator("#page-pane")
      .evaluate((element) => element.scrollHeight),
  });
  const before = await standing();
  const { height } = await rectangleOf(foot);

  delivery.refusal = "The session is busy.";
  await fieldIn(page, "overview").fill("Count them again, please.");
  await sendButton(page).click();
  await expect(foot).toContainText("Could not deliver.");
  expect(await standing(), "with the line").toEqual(before);

  await foot.getByRole("button", { name: "Discard" }).click();
  await expect
    .poll(async () => (await rectangleOf(foot)).height)
    .toBeCloseTo(height, 0);
  expect(await standing(), "without it").toEqual(before);
});

test("what did not arrive stays in the Overview of a session that has ended", async ({
  page,
  sessions,
  isMobile,
}, { project }) => {
  const copied = await standInForClipboard(page);
  const { sid } = await sessions.add({ items: shelves() });
  const delivery = await StandInDelivery.to(page, sid);
  await page.clock.install();
  await page.goto(`/#${sid}`);
  await showOverviewAlone(page, isMobile);
  const foot = overviewFoot(page);
  const lines = foot.locator(".sent-message");
  const send = async (text: string) => {
    await fieldIn(page, "overview").fill(text);
    await sendButton(page).click();
    await expect(lines.first()).toContainText(text);
  };
  if (isMobile) await openMessageBox(page);

  await send("Is shelf 4 done?");
  await delivery.becomes("unconfirmed");
  await expect(lines).toContainText("Sent, not confirmed.");
  await send("Label shelf 5.");
  delivery.refusal = "The session has just ended.";
  await send("Then label shelf 6.");
  await delivery.endsSession();

  await expect(boxIn(page, "overview")).toHaveCount(0);
  await expect(lines).toContainText([
    "Could not deliver. The session has just ended.",
    "Not known whether it arrived.",
    "Sent, not confirmed.",
  ]);
  await expect(lines.getByRole("button")).toHaveText(
    Array(3).fill(["Copy", "Discard"]).flat(),
  );
  const list = foot.locator(".sent-messages > ul");
  const { height: listed, visibleHeight } = await scrollOf(list);
  expect(listed, "the list scrolls").toBeGreaterThan(visibleHeight);
  await expectWholeButtons(lines.first());
  await list.evaluate((element) => (element.scrollTop = element.scrollHeight));
  await expectWholeButtons(lines.last());
  await lines.first().getByRole("button", { name: "Copy" }).click();
  expect(await copied()).toEqual(["Then label shelf 6."]);

  const room = () =>
    listsScroller(page, project.name).evaluate(
      (element) => element.scrollHeight,
    );
  const before = await room();
  const { height } = await rectangleOf(foot);
  for (const left of [2, 1, 0]) {
    await lines.first().getByRole("button", { name: "Discard" }).click();
    await expect(lines).toHaveCount(left);
  }
  if (isMobile) {
    /* A phone's header does not say it. */
    await expect(foot).toHaveText("This session has ended.");
    await closeMessageBox(page);
    await expect(messageButton(page)).toHaveAccessibleName(
      "Messages: This session has ended.",
    );
  } else {
    await expect(foot).toHaveCount(0);
    await expect
      .poll(async () => Math.abs(before - (await room()) - height))
      .toBeLessThanOrEqual(1);
  }
});

test("the last row and the last fold scroll clear of the foot, whatever it says", async ({
  page,
  sessions,
  isMobile,
}, { project }) => {
  const { sid } = await sessions.add({
    items: {
      ...shelves(),
      "count-done": {
        kind: "action",
        title: "Count the returns",
        status: "done",
      },
    },
  });
  await StandInDelivery.to(page, sid);
  await page.goto(`/#${sid}`);
  await showOverviewAlone(page, isMobile);
  await expect(boxIn(page, "overview")).toBeVisible();
  const scroller = listsScroller(page, project.name);
  const expectClear = (last: Locator, what: string) =>
    expect
      .poll(
        async () => {
          await scroller.evaluate(
            (element) => (element.scrollTop = element.scrollHeight),
          );
          const { bottom } = await rectangleOf(last);
          return bottom - (await endOfLists(page, project.name));
        },
        { message: `how far ${what} reaches under the foot` },
      )
      .toBeLessThanOrEqual(0);
  const fold = page.locator("#finished-items-toggle");
  await expectClear(fold, "the fold");

  if (isMobile) await openMessageBox(page);
  const { height } = await rectangleOf(overviewFoot(page));
  await fieldIn(page, "overview").fill("Count them again, please.");
  await sendButton(page).click();
  await expect(page.locator(".overview-foot .sent-message")).toBeVisible();
  await fieldIn(page, "overview").blur();
  await expect
    .poll(async () => (await rectangleOf(overviewFoot(page))).height)
    .toBeGreaterThan(height);
  if (isMobile) await closeMessageBox(page);
  await expectClear(fold, "the fold with a state line");

  await fold.click();
  await expect(rowOf(page, "count-done")).toBeVisible();
  await expectClear(itemRows(page).last(), "the last row with a state line");
});

test("a message says what became of it, and one that did not arrive is left to the user", async ({
  page,
  sessions,
  isMobile,
}) => {
  if (isMobile) await page.setViewportSize({ width: 375, height: 667 });
  const copied = await standInForClipboard(page);
  const { sid } = await sessions.add({ items: shelves() });
  const delivery = await StandInDelivery.to(page, sid);
  await page.clock.install();
  await page.goto(`/#${sid}`);
  await showOverviewAlone(page, isMobile);
  const field = fieldIn(page, "overview");
  const line = page.locator(".overview-foot .sent-message");
  const press = (name: string) =>
    line.getByRole("button", { name, exact: true }).click();
  const send = async (text: string) => {
    await field.fill(text);
    await expect(sendButton(page)).toBeEnabled();
    await sendButton(page).press("Space");
    await expect(field).toHaveValue("");
    await expect(sendButton(page)).toBeDisabled();
    await expect(sendButton(page)).toBeFocused();
  };

  if (isMobile) await openMessageBox(page);

  await field.fill(" \n ");
  await expect(sendButton(page)).toBeDisabled();
  await field.fill("");

  await send("Label shelf 3 first.");
  await expect(line).toContainText("Label shelf 3 first.");
  await expect(line).toContainText("Sending.");
  await expect(line.getByRole("button")).toHaveCount(0);
  await delivery.becomes("delivered");
  await expect(line).toContainText("Delivered.");
  await field.fill("Then");
  await expect(line).toHaveCount(0);

  delivery.refusal = "The session has just ended.";
  await send("Then label shelf 4.");
  await expect(line).toContainText(
    "Could not deliver. The session has just ended.",
  );
  await press("Copy");
  await expect(
    line.getByRole("button", { name: "Copied", exact: true }),
  ).toBeVisible();
  expect(await copied()).toEqual(["Then label shelf 4."]);

  delivery.refusal = null;
  await press("Send again");
  await expect(line).toContainText("Sending.");
  await expect(line).toHaveCount(1);
  expect(delivery.texts).toEqual([
    "Label shelf 3 first.",
    "Then label shelf 4.",
    "Then label shelf 4.",
  ]);
  await delivery.forgets();
  await expect(line).toContainText("Not known whether it arrived.");
  await press("Discard");
  await expect(line).toHaveCount(0);

  await send("Is shelf 4 done?");
  await expect(line).toContainText("Sending.");
  await delivery.becomes("unconfirmed");
  await expect(line).toContainText("Sent, not confirmed.");
  await expect(line.getByRole("button")).toHaveText([
    "Send again",
    "Copy",
    "Discard",
    "Open Control",
  ]);
  await expectWholeButtons(line);
  /* One row where the font lets the four stand beside each other, and a second one else. */
  const buttons = await line.getByRole("button").evaluateAll((elements) => {
    const row = elements[0]!.parentElement!;
    const gap = parseFloat(getComputedStyle(row).columnGap);
    const boxes = elements.map((element) => element.getBoundingClientRect());
    const needed = boxes.reduce((sum, box) => sum + box.width + gap, -gap);
    return {
      rows: new Set(boxes.map((box) => box.top)).size,
      fit: needed <= row.getBoundingClientRect().width + 0.5,
    };
  });
  expect.soft(buttons.rows, "the rows of buttons").toBe(buttons.fit ? 1 : 2);
  if (suiteFont() === undefined)
    expect
      .soft(await linesOfText(line.locator("> .hint")), "the sentence's lines")
      .toBeLessThanOrEqual(2);
  await press("Open Control");
  await expect(boxIn(page, "control")).toBeVisible();
  expect(delivery.texts).toHaveLength(4);
});

test("what only the terminal takes leads to Control with the text", async ({
  page,
  sessions,
  isMobile,
}) => {
  const { sid } = await sessions.add({ items: shelves() });
  const delivery = await StandInDelivery.to(page, sid);
  await page.goto(`/#${sid}`);
  await showOverviewAlone(page, isMobile);
  const foot = overviewFoot(page);

  for (const text of ["/compact", "!ls shelves"])
    await test.step(text, async () => {
      if (isMobile) await openMessageBox(page);
      await fieldIn(page, "overview").fill(text);
      await expect(foot).toContainText(
        "Input that begins with / or ! goes to the terminal.",
      );
      await expect(sendButton(page)).toBeDisabled();
      await foot.getByRole("button", { name: "Open Control" }).click();
      await expect(fieldIn(page, "control")).toHaveValue(text);
      await leaveControl(page, isMobile);
    });

  if (isMobile) await openMessageBox(page);
  await fieldIn(page, "overview").fill("This is the shelf.");
  await boxIn(page, "overview")
    .getByRole("button", { name: "Add images" })
    .click();
  await expect(boxIn(page, "control")).toBeVisible();
  await expect(fieldIn(page, "control")).toHaveValue("This is the shelf.");
  expect(delivery.texts).toEqual([]);
});

test("only a live session that takes messages has a box", async ({
  page,
  sessions,
  isMobile,
}) => {
  const holding = (item: string) => ({
    items: { [item]: { kind: "decision", title: "How long?" } },
  });
  const [refusing, older, paused, ended] = await sessions.addAll([
    holding("of-refusing"),
    holding("of-older"),
    holding("of-paused"),
    { ...holding("of-ended"), ended: true },
  ]);
  const itemOf: Record<string, string> = {
    [refusing.sid]: "of-refusing",
    [older.sid]: "of-older",
    [paused.sid]: "of-paused",
    [ended.sid]: "of-ended",
  };
  const replies = await BoardReplies.of(page);
  const askedAt = new Date().toISOString();
  replies.change((reply) => {
    changeSession(reply, refusing.sid, { takesMessages: false });
    changeSession(reply, older.sid, { takesMessages: undefined });
    changeSession(reply, paused.sid, {
      takesMessages: true,
      pause: { askedAt, pausedAt: askedAt, state: "paused", words: "Paused" },
    });
  });
  const foot = overviewFoot(page);
  const box = boxIn(page, "overview");
  const show = async ({ sid }: { sid: string }) => {
    await page.evaluate((address) => (location.hash = address), sid);
    await expect(rowOf(page, itemOf[sid])).toBeVisible();
  };

  await page.goto(`/#${refusing.sid}`);
  await showOverviewAlone(page, isMobile);
  await expect(foot).toContainText("Takes no messages from the board.");
  await expect(box).toHaveCount(0);

  await show(paused);
  await expect(box).toBeVisible();
  await show(older);
  await expect(foot).toHaveCount(0);
  if (isMobile)
    await expect(messageButton(page)).toHaveAttribute("aria-disabled", "true");
  await show(paused);
  await expect(box).toBeVisible();
  await show(ended);
  await expect(box).toHaveCount(0);
  expect(
    await page.getByText("This session has ended").count(),
    "how often the reason is given",
  ).toBeLessThanOrEqual(1);

  await show(refusing);
  if (isMobile) {
    await expect(messageButton(page)).toHaveAttribute("data-dimmed");
    await openMessageBox(page);
  }
  await foot.getByRole("button", { name: "Open Control" }).click();
  if (isMobile)
    await expect(placeButton(page, "control")).toHaveAttribute(
      "aria-current",
      "true",
    );
  await expect(boxIn(page, "control")).toBeVisible();
  await expect(foot).toHaveCount(0);
});

test("at a desk the row under the lists looks as in the Control view, between the edges of the search field and without keys", async ({
  page,
  isMobile,
  sessions,
}) => {
  test.skip(isMobile, "a phone's row stands in a box");
  const { sid } = await sessions.add({ items: shelves(3) });
  await StandInDelivery.to(page, sid);
  await page.goto(`/#${sid}`);
  await showOverviewAlone(page, isMobile);
  const row = messageRow(page, "overview");
  await expect(row.box).toBeVisible();
  await expect(page.locator("#key-row")).toBeHidden();

  await expectOneRow(row, 34);
  const search = page.getByRole("searchbox", { name: "Search items" });
  await expectSideEdges(row, await rectangleOf(search));
  expect(
    (await rectangleOf(row.box)).top -
      (await rectangleOf(overviewFoot(page))).top,
    "over the row",
  ).toBeCloseTo(8, 1);

  await expectShapes(page, row);
  await expectNoLinesInRow(page, row);
  for (const colorScheme of ["light", "dark"] as const) {
    await page.emulateMedia({ colorScheme });
    const surface = await computedColour(page, "var(--bg)");
    for (const control of [row.picture, row.field])
      await expect.poll(() => fillOf(control)).toBe(surface);
  }
});

test("a phone's row looks as in the Control view, evenly inside its box and without keys, and as a part of an open keyboard", async ({
  page,
  isMobile,
  sessions,
}) => {
  test.skip(!isMobile, "the phone's arrangement only");
  const keyboard = await PhoneKeyboard.of(page);
  const { sid } = await sessions.add({ items: shelves(3) });
  await StandInDelivery.to(page, sid);
  await page.clock.install();
  await page.goto(`/#${sid}`);
  await openMessageBox(page);
  const foot = overviewFoot(page);
  const row = messageRow(page, "overview");
  const close = foot.getByRole("button", { name: "Close the message box" });
  await expect(row.box).toBeVisible();
  await expect(page.locator("#key-row")).toBeHidden();

  await expectOneRow(row, 44);
  const box = await rectangleOf(foot);
  const first = await rectangleOf(close);
  const last = await rectangleOf(row.send);
  expect(first.width, "the close button's width").toBeCloseTo(44, 1);
  expect(
    [
      first.left - box.left,
      first.top - box.top,
      box.right - last.right,
      last.top - box.top,
      box.bottom - last.bottom,
    ].map(Math.round),
    "from the box's edges to its controls",
  ).toEqual([6, 6, 6, 6, 6]);
  await expectSideEdges(row, { left: first.right + 8, right: last.right });

  await expectShapes(page, row);
  await expectNoLinesInRow(page, row);
  await expectNoLines(close, "at rest");

  const expectFills = async (fills: { button: string; field: string }) => {
    for (const [control, fill] of [
      [close, fills.button],
      [row.picture, fills.button],
      [row.field, fills.field],
    ] as const)
      await expect
        .poll(() => fillOf(control))
        .toBe(await computedColour(page, fill));
  };
  for (const colorScheme of ["light", "dark"] as const)
    await test.step(colorScheme, async () => {
      await page.emulateMedia({ colorScheme });
      await expectFills({
        button: "var(--message-fill)",
        field: "var(--message-fill)",
      });

      await row.field.tap();
      await keyboard.leaves({ height: 400, top: 0 });
      await page.clock.runFor(SETTLED_MS);
      await expect
        .poll(() => fillOf(foot))
        .toBe(await computedColour(page, "var(--keyboard-ground)"));
      await expectFills({
        button: "var(--keyboard-function)",
        field: "var(--keyboard-field)",
      });
      await row.field.blur();
      await keyboard.closes();
      await page.clock.runFor(SETTLED_MS);
    });
});
