/* The message button beside the bar of the places, the row the two make, and the box that opens from
   the button. The sessions and the delivery of messages are stand-ins. */

import type { Locator, Page } from "@playwright/test";

import { BoardReplies, changeSession } from "./board-replies";
import { deployEntry, DeployQueue, pullUrl } from "./deploy-queue";
import {
  atRest,
  closeBoxButton,
  closeMessageBox,
  expectBoxClosed,
  expectBoxOpen,
  messageButton,
  openMessageBox,
} from "./message-button";
import { backButton, openPlace, placeButton } from "./navigation";
import {
  itemRows,
  openedSheet,
  overviewFoot,
  rowOf,
  shelves,
} from "./overview";
import { PhoneKeyboard } from "./phone-keyboard";
import { StandInDelivery } from "./stand-in-delivery";
import { rectangleOf } from "./support/geometry";
import { expect, test } from "./support/test";
import { useWideFont } from "./support/wide-font";

const INITIATIVE = {
  name: "catalogue-migration",
  phases: [{ title: "Export the records", status: "in_progress" }],
};

const NAME = "Message to the session";
const THREE_LINES = "Count the returns.\nThen the loans.\nThen the holds.";
const PHONES = [
  { width: 375, height: 667 },
  { width: 744, height: 1133 },
];

const bar = (page: Page) => page.locator("#places-bar");
const field = (page: Page) =>
  page.locator('.message-box[data-place="overview"] .message-text');
const controlField = (page: Page) =>
  page.locator('.message-box[data-place="control"] .message-text');
const sendButton = (page: Page) =>
  page.locator('.message-box[data-place="overview"] .message-send');
const mark = (page: Page) => messageButton(page).locator(".message-mark");
const sentLines = (page: Page) => overviewFoot(page).locator(".sent-message");
const pane = (page: Page) => page.locator("#page-pane");

/** Opens the box, sends `text` and closes the box again. */
async function send(page: Page, text: string): Promise<void> {
  await openMessageBox(page);
  await field(page).fill(text);
  await sendButton(page).tap();
  await expect(sentLines(page).first()).toContainText(text);
  await closeMessageBox(page);
}

const focusIsNowhere = (page: Page) =>
  page.evaluate(() => document.activeElement === document.body);

/** What is on top at a point, and what the row of the places stands over there. */
const seenAt = (page: Page, point: { x: number; y: number }) =>
  page.evaluate(({ x, y }) => {
    const row = document.getElementById("places-row")!;
    const stack = document.elementsFromPoint(x, y);
    const under = stack.find((element) => !row.contains(element));
    return {
      onRow: row.contains(stack[0]),
      under: under?.closest(".overview-foot")
        ? "foot"
        : under?.closest("#page-pane")
          ? "list"
          : under?.className,
    };
  }, point);

test("the desk's arrangement has no message button", async ({
  page,
  sessions,
  isMobile,
}) => {
  test.skip(isMobile, "the desk's arrangement only");
  const { sid } = await sessions.add({ items: shelves() });
  await StandInDelivery.to(page, sid);
  await page.goto(`/#${sid}`);
  await expect(rowOf(page, "shelf-01")).toBeVisible();
  await expect(messageButton(page)).toHaveCount(0);
  await expect(page.locator(".message-close")).toHaveCount(0);
});

test.describe("on a phone", () => {
  test.skip(({ isMobile }) => !isMobile, "the phone's arrangement only");

  for (const viewport of PHONES)
    test.describe(`${viewport.width}x${viewport.height}`, () => {
      test.use({ viewport });

      for (const isWide of [false, true])
        test(`the button stands beside the bar in one centred row${isWide ? ", in a wide font too" : ""}`, async ({
          page,
          sessions,
        }) => {
          const { sid } = await sessions.add({
            items: shelves(),
            initiative: INITIATIVE,
          });
          await page.goto(`/#${sid}`);
          if (isWide) await useWideFont(page);
          await expect(messageButton(page)).toBeVisible();

          const places = await rectangleOf(bar(page));
          const button = await rectangleOf(messageButton(page));
          expect(button.width, "the button's width").toBeCloseTo(56, 0);
          expect(button.height, "the button's height").toBeCloseTo(56, 0);
          await expect(messageButton(page)).toHaveCSS("border-radius", "28px");
          expect(button.top, "the button's top").toBeCloseTo(places.top, 0);
          expect(button.bottom, "the button's end").toBeCloseTo(
            places.bottom,
            0,
          );
          expect(button.left - places.right, "beside the bar").toBeCloseTo(
            8,
            0,
          );
          expect(places.left, "the left inset").toBeGreaterThanOrEqual(12);
          expect(button.right, "the right inset").toBeLessThanOrEqual(
            viewport.width - 12,
          );
          expect(places.bottom, "over the lower edge").toBeLessThanOrEqual(
            viewport.height - 12,
          );
          expect(
            Math.abs(places.left - (viewport.width - button.right)),
            "how far the row is off the middle",
          ).toBeLessThanOrEqual(1);

          const buttons = await bar(page)
            .locator(".place-button")
            .evaluateAll((elements) =>
              elements.map((element) => ({
                width: element.getBoundingClientRect().width,
                /* The label is text of the button itself. The count stands out of its drawing. */
                isCut: element.scrollWidth > element.clientWidth,
              })),
            );
          expect(buttons).toHaveLength(3);
          for (const { width, isCut } of buttons) {
            expect(isCut, "a label is cut").toBe(false);
            if (viewport.width === 375)
              expect(width, "a place's width").toBeGreaterThanOrEqual(64);
            else expect(width, "a place's width").toBeCloseTo(112, 0);
          }
        });
    });

  test("the row stays inside the safe areas", async ({ page, sessions }) => {
    const { sid } = await sessions.add({
      items: shelves(),
      initiative: INITIATIVE,
    });
    await page.goto(`/#${sid}`);
    await expect(messageButton(page)).toBeVisible();
    const devtools = await page.context().newCDPSession(page);
    await devtools.send("Emulation.setSafeAreaInsetsOverride", {
      insets: { bottom: 20, left: 20, right: 20 },
    });
    const { width, height } = page.viewportSize()!;

    await expect
      .poll(async () => height - (await rectangleOf(bar(page))).bottom)
      .toBeCloseTo(20, 0);
    expect((await rectangleOf(bar(page))).left).toBeGreaterThanOrEqual(20);
    expect((await rectangleOf(messageButton(page))).right).toBeLessThanOrEqual(
      width - 20,
    );
    expect((await rectangleOf(messageButton(page))).bottom).toBeCloseTo(
      height - 20,
      0,
    );
  });

  test("the bar stands in the same place in every view of a session", async ({
    page,
    sessions,
  }) => {
    const { sid } = await sessions.add({
      items: shelves(),
      initiative: INITIATIVE,
    });
    await page.goto(`/#${sid}`);
    await expect(messageButton(page)).toBeVisible();
    const inItems = await rectangleOf(bar(page));
    for (const place of ["initiative", "control"] as const) {
      await openPlace(page, place);
      await expect.poll(() => rectangleOf(bar(page))).toEqual(inItems);
    }
  });

  test("the list is seen around the row, and its end scrolls clear of the row", async ({
    page,
    sessions,
  }) => {
    const { sid } = await sessions.add({ items: shelves(40) });
    await StandInDelivery.to(page, sid);
    await page.goto(`/#${sid}`);
    await expect(messageButton(page)).toBeVisible();
    await expect(overviewFoot(page)).toHaveCSS("opacity", "0");
    await pane(page).evaluate((element) => (element.scrollTop = 300));

    const row = await rectangleOf(page.locator("#places-row"));
    const places = await rectangleOf(bar(page));
    const middle = places.top + places.height / 2;
    for (const [where, point, onRow] of [
      ["left of the row", { x: row.left - 6, y: middle }, false],
      ["right of the row", { x: row.right + 6, y: middle }, false],
      ["in the gap", { x: places.right + 4, y: middle }, true],
      [
        "below the row",
        { x: places.left + places.width / 2, y: places.bottom + 6 },
        true,
      ],
    ] as const)
      expect.soft(await seenAt(page, point), where).toMatchObject({
        onRow,
        under: "list",
      });

    await pane(page).evaluate(
      (element) => (element.scrollTop = element.scrollHeight),
    );
    const last = itemRows(page).last();
    await expect(last).toBeInViewport({ ratio: 1 });
    expect((await rectangleOf(last)).bottom).toBeLessThanOrEqual(row.top);
  });

  for (const where of ["at the top", "at the end"])
    test(`the box opens and closes without moving the list, ${where} of it`, async ({
      page,
      sessions,
    }) => {
      const { sid } = await sessions.add({ items: shelves(40) });
      await StandInDelivery.to(page, sid);
      await page.goto(`/#${sid}`);
      await expect(messageButton(page)).toBeVisible();
      if (where === "at the end")
        await pane(page).evaluate(
          (element) => (element.scrollTop = element.scrollHeight),
        );
      const standing = async () => ({
        scrolled: await pane(page).evaluate((element) => element.scrollTop),
        rows: await itemRows(page).evaluateAll((rows) =>
          rows.map((row) => row.getBoundingClientRect().top),
        ),
      });
      const before = await standing();

      await openMessageBox(page);
      expect(await standing(), "with the box").toEqual(before);
      await field(page).fill(THREE_LINES);
      expect(await standing(), "with three lines").toEqual(before);
      await closeMessageBox(page);
      expect(await standing(), "after it").toEqual(before);
    });

  test("a press of the button puts the focus into the field at once", async ({
    page,
    sessions,
  }) => {
    const { sid } = await sessions.add({ items: shelves() });
    await StandInDelivery.to(page, sid);
    await page.goto(`/#${sid}`);
    await expect(messageButton(page)).toBeVisible();

    const hasFocus = await page.evaluate(() => {
      document.getElementById("message-button")!.click();
      return document.activeElement?.matches(
        '.message-box[data-place="overview"] .message-text',
      );
    });
    expect(hasFocus, "in the task of the press").toBe(true);
    await expectBoxOpen(page);
    await closeMessageBox(page);

    await messageButton(page).tap();
    await page.keyboard.press("a");
    await expect(field(page)).toHaveValue("a");
  });

  test("the button is drawn pressed as soon as a pointer is down on it", async ({
    page,
    sessions,
  }) => {
    const { sid } = await sessions.add({ items: shelves() });
    await StandInDelivery.to(page, sid);
    await page.goto(`/#${sid}`);
    const button = messageButton(page);
    await expect(button).toBeVisible();
    const chosen = await placeButton(page, "items").evaluate(
      (element) => getComputedStyle(element).backgroundColor,
    );
    await button.evaluate((element) =>
      element.addEventListener("pointerdown", () =>
        requestAnimationFrame(() => {
          element.dataset.drawn = getComputedStyle(element).backgroundColor;
        }),
      ),
    );
    const { left, top, width, height } = await rectangleOf(button);

    await page.mouse.move(left + width / 2, top + height / 2);
    await page.mouse.down();
    await expect(button).toHaveAttribute("data-drawn", chosen);
    await page.mouse.up();
  });

  for (const isWide of [false, true])
    test.describe(isWide ? "in a wide font" : "in the suite's font", () => {
      test.use({ viewport: PHONES[0] });

      test("the open box takes the row's place and grows at its upper edge", async ({
        page,
        sessions,
      }) => {
        const { sid } = await sessions.add({ items: shelves() });
        await StandInDelivery.to(page, sid);
        await page.goto(`/#${sid}`);
        if (isWide) await useWideFont(page);
        const places = await rectangleOf(bar(page));
        await openMessageBox(page);

        const one = await rectangleOf(overviewFoot(page));
        expect(one.height, "as high as the bar").toBeCloseTo(places.height, 0);
        expect(one.bottom, "on the bar's lower edge").toBeCloseTo(
          places.bottom,
          0,
        );
        for (const control of [
          closeBoxButton(page),
          page.getByRole("button", { name: "Add images" }),
          field(page),
          sendButton(page),
        ]) {
          const { left, top, right, bottom } = await rectangleOf(control);
          expect(left).toBeGreaterThanOrEqual(one.left);
          expect(top).toBeGreaterThanOrEqual(one.top);
          expect(right).toBeLessThanOrEqual(one.right);
          expect(bottom).toBeLessThanOrEqual(one.bottom);
        }
        expect(
          (await rectangleOf(field(page))).width,
          "the field's width",
        ).toBeGreaterThanOrEqual(120);
        const spare = await field(page).evaluate((element) => {
          const style = getComputedStyle(element);
          const context = document.createElement("canvas").getContext("2d")!;
          context.font = style.font;
          return (
            element.clientWidth -
            parseFloat(style.paddingLeft) -
            parseFloat(style.paddingRight) -
            context.measureText("Message").width
          );
        });
        await expect(field(page)).toHaveAttribute("placeholder", "Message");
        expect(spare, "beside the placeholder").toBeGreaterThanOrEqual(0);

        await field(page).fill(THREE_LINES);
        await expect
          .poll(async () => (await rectangleOf(overviewFoot(page))).height)
          .toBeGreaterThan(one.height);
        const grown = await rectangleOf(overviewFoot(page));
        expect(grown.bottom).toBeCloseTo(one.bottom, 0);
        expect(grown.left).toBeCloseTo(one.left, 0);
        expect(grown.right).toBeCloseTo(one.right, 0);
      });
    });

  test("what the box tells stands over the field, which stays in its place", async ({
    page,
    sessions,
  }) => {
    const { sid } = await sessions.add({ items: shelves() });
    const delivery = await StandInDelivery.to(page, sid);
    await page.goto(`/#${sid}`);
    await openMessageBox(page);
    const alone = await rectangleOf(field(page));
    const expectOverField = async (told: string) => {
      const part = await rectangleOf(overviewFoot(page).locator(told));
      expect(part.top, told).toBeGreaterThanOrEqual(
        (await rectangleOf(overviewFoot(page))).top,
      );
      expect(part.bottom, told).toBeLessThanOrEqual(
        (await rectangleOf(field(page))).top,
      );
    };

    await field(page).fill("/compact");
    await expect(overviewFoot(page)).toContainText(
      "Input that begins with / or ! goes to the terminal.",
    );
    await expectOverField(".delivery-notes");

    await field(page).fill("Count them again, please.");
    await sendButton(page).tap();
    await expect(sentLines(page)).toContainText("Sending.");
    await expectOverField(".sent-message");
    await expect.poll(() => rectangleOf(field(page))).toEqual(alone);

    delivery.refusal = "The session is busy.";
    await field(page).fill("And the loans.");
    await sendButton(page).tap();
    await expect(overviewFoot(page)).toContainText("Could not deliver.");
    await field(page).fill("And the holds.");
    await sendButton(page).focus();
    await page.keyboard.press("Tab");
    expect(
      await page.evaluate(() =>
        Boolean(document.activeElement?.closest(".sent-messages")),
      ),
      "Tab goes from Send to the messages sent",
    ).toBe(true);
  });

  test("a long message sent is told on two lines, and the box grows upward for it", async ({
    page,
    sessions,
  }) => {
    const { sid } = await sessions.add({ items: shelves() });
    await StandInDelivery.to(page, sid);
    await page.goto(`/#${sid}`);
    await openMessageBox(page);
    const alone = await rectangleOf(field(page));
    const box = await rectangleOf(overviewFoot(page));

    await field(page).fill("Count the returns of the week. ".repeat(10));
    await sendButton(page).tap();
    await expect(sentLines(page)).toContainText("Sending.");
    const text = sentLines(page).locator(".sent-message-text");
    const leading = await text.evaluate((element) =>
      parseFloat(getComputedStyle(element).lineHeight),
    );
    expect((await rectangleOf(text)).height).toBeCloseTo(2 * leading, 0);

    await expect.poll(() => rectangleOf(field(page))).toEqual(alone);
    const grown = await rectangleOf(overviewFoot(page));
    expect(grown.bottom).toBeCloseTo(box.bottom, 0);
    expect(grown.top).toBeLessThanOrEqual(box.top - 2 * leading);
  });

  for (const scheme of ["light", "dark"] as const)
    test(`nothing of the list shows through the open box in the ${scheme} scheme`, async ({
      page,
      sessions,
    }) => {
      const { sid } = await sessions.add({ items: shelves() });
      await StandInDelivery.to(page, sid);
      await page.emulateMedia({ colorScheme: scheme });
      await page.goto(`/#${sid}`);
      await openMessageBox(page);
      const alphaOf = (part: Locator) =>
        part.evaluate((element) => {
          const { backgroundColor } = getComputedStyle(element);
          return Number(backgroundColor.match(/[\d.]+/g)![3] ?? 1);
        });

      expect(await alphaOf(overviewFoot(page)), "the box").toBe(1);
      await field(page).fill("Count them.");
      await sendButton(page).tap();
      await expect(sentLines(page)).toContainText("Count them.");
      expect(await alphaOf(overviewFoot(page)), "with a message sent").toBe(1);
      for (const part of [bar(page), messageButton(page)])
        expect(await alphaOf(part), "the row").toBeLessThan(1);
    });

  test("Tab reaches the row while the box is closed, and the box alone while it is open", async ({
    page,
    sessions,
  }) => {
    const { sid } = await sessions.add({ items: shelves() });
    await StandInDelivery.to(page, sid);
    await page.goto(`/#${sid}`);
    await placeButton(page, "items").focus();
    await page.keyboard.press("Tab");
    await expect(placeButton(page, "control")).toBeFocused();
    await page.keyboard.press("Tab");
    await expect(messageButton(page)).toBeFocused();

    await openMessageBox(page);
    await expect(page.getByRole("group", { name: NAME })).toBeVisible();
    await expect(bar(page)).toHaveAttribute("inert", "");
    await expect(messageButton(page)).toHaveAttribute("inert", "");
    await field(page).fill("Count them.");
    await closeBoxButton(page).focus();
    for (const next of [
      page.getByRole("button", { name: "Add images" }),
      field(page),
      sendButton(page),
    ]) {
      await page.keyboard.press("Tab");
      await expect(next).toBeFocused();
    }
  });

  test("on the keyboard the box stands on the frame's lower edge, and focus returns to the button once the row does", async ({
    page,
    sessions,
  }) => {
    const keyboard = await PhoneKeyboard.of(page);
    const { sid } = await sessions.add({ items: shelves() });
    await StandInDelivery.to(page, sid);
    await page.goto(`/#${sid}`);
    const open = async () => {
      await openMessageBox(page);
      await keyboard.leaves({ height: 420, top: 0 });
      await expect(page.locator("#places-row")).toBeHidden();
    };

    await open();
    await expect
      .poll(async () => {
        const { bottom, areaHeight } = await keyboard.inVisibleArea(
          overviewFoot(page),
        );
        return Math.abs(bottom - areaHeight);
      })
      .toBeLessThanOrEqual(1);
    const { left, right } = await rectangleOf(overviewFoot(page));
    expect(left).toBeCloseTo(0, 0);
    expect(right).toBeCloseTo(page.viewportSize()!.width, 0);

    await closeBoxButton(page).tap();
    await keyboard.closes();
    await expect(messageButton(page)).toBeFocused();

    await open();
    await page.keyboard.press("Escape");
    await keyboard.closes();
    await expect(messageButton(page)).toBeFocused();
  });

  test("the close button and Escape close the box and give the focus to the button", async ({
    page,
    sessions,
  }) => {
    const { sid } = await sessions.add({ items: shelves() });
    await StandInDelivery.to(page, sid);
    await page.goto(`/#${sid}`);

    await openMessageBox(page);
    await closeMessageBox(page);
    await expect(messageButton(page)).toBeFocused();

    await openMessageBox(page);
    await page.keyboard.press("Escape");
    await expectBoxClosed(page);
    await expect(messageButton(page)).toBeFocused();
  });

  test("a tap outside the box closes it and does nothing else", async ({
    page,
    sessions,
  }) => {
    const { sid } = await sessions.add({ items: shelves(30) });
    await StandInDelivery.to(page, sid);
    await page.goto(`/#${sid}`);

    await test.step("on a row", async () => {
      await openMessageBox(page);
      await rowOf(page, "shelf-02").tap();
      await expectBoxClosed(page);
      await expect(openedSheet(page)).toBeHidden();
      expect(await focusIsNowhere(page)).toBe(true);
      await rowOf(page, "shelf-02").tap();
      await expect(openedSheet(page)).toBeVisible();
      await page.keyboard.press("Escape");
      await expect(openedSheet(page)).toBeHidden();
    });

    await test.step("on a text field", async () => {
      const search = page.getByRole("searchbox", { name: "Search items" });
      await openMessageBox(page);
      await search.tap();
      await expectBoxClosed(page);
      await expect(search).not.toBeFocused();
      expect(await focusIsNowhere(page)).toBe(true);
    });

    await test.step("on Back in the top bar", async () => {
      await openMessageBox(page);
      await backButton(page).tap();
      await expectBoxClosed(page);
      await expect(page).toHaveURL(new RegExp(`#${sid}$`));
      await expect(page.locator("#tabs")).toBeHidden();
      await backButton(page).tap();
      await expect(page.locator("#tabs")).toBeVisible();
    });
  });

  test("scrolling and a loss of focus leave the box open, and a tap after a scroll closes it", async ({
    page,
    sessions,
  }) => {
    const { sid } = await sessions.add({ items: shelves(40) });
    await StandInDelivery.to(page, sid);
    await page.goto(`/#${sid}`);
    await openMessageBox(page);

    await field(page).blur();
    await expect(overviewFoot(page)).toHaveAttribute("data-floating", "open");

    const devtools = await page.context().newCDPSession(page);
    const { width } = page.viewportSize()!;
    for (const y of [400, 350, 300, 250, 200])
      await devtools.send("Input.dispatchTouchEvent", {
        type: y === 400 ? "touchStart" : "touchMove",
        touchPoints: [{ x: width / 2, y }],
      });
    await devtools.send("Input.dispatchTouchEvent", {
      type: "touchEnd",
      touchPoints: [],
    });
    await expect
      .poll(() => pane(page).evaluate((element) => element.scrollTop))
      .toBeGreaterThan(0);
    await expect(overviewFoot(page)).toHaveAttribute("data-floating", "open");

    await page.touchscreen.tap(width / 2, 300);
    await expectBoxClosed(page);
    await expect(openedSheet(page)).toBeHidden();
  });

  test("a send leaves the box open and empties the field", async ({
    page,
    sessions,
  }) => {
    const { sid } = await sessions.add({ items: shelves() });
    await StandInDelivery.to(page, sid);
    await page.goto(`/#${sid}`);
    await openMessageBox(page);
    await field(page).fill("Count them again, please.");
    await sendButton(page).tap();
    await expect(field(page)).toHaveValue("");
    await expect(sentLines(page)).toContainText("Sending.");
    await expect(overviewFoot(page)).toHaveAttribute("data-floating", "open");
  });

  test("a change of place, session or arrangement, and a sheet, close the box", async ({
    page,
    sessions,
  }) => {
    const scene = { items: shelves(), initiative: INITIATIVE };
    const [first, second] = await sessions.addAll([scene, scene]);
    await StandInDelivery.to(page, first.sid);
    await page.goto(`/#${first.sid}`);
    const openAndLeaveField = async () => {
      await openMessageBox(page);
      await closeBoxButton(page).focus();
    };

    await openAndLeaveField();
    await page.keyboard.press("2");
    await expectBoxClosed(page);

    await openAndLeaveField();
    await page.keyboard.press("3");
    await expect(overviewFoot(page)).toHaveCount(0);

    await openPlace(page, "items");
    await openMessageBox(page);
    await rowOf(page, "shelf-12").dispatchEvent("click");
    await expect(openedSheet(page)).toBeVisible();
    await expect(messageButton(page)).toHaveAttribute("aria-expanded", "false");
    await page.keyboard.press("Escape");
    await expect(openedSheet(page)).toBeHidden();

    await openMessageBox(page);
    await page.evaluate((address) => (location.hash = address), second.sid);
    await expect(messageButton(page)).toHaveAttribute("aria-expanded", "false");

    await page.evaluate((address) => (location.hash = address), first.sid);
    await openMessageBox(page);
    await page.setViewportSize({ width: 1400, height: 900 });
    await expect(messageButton(page)).toHaveCount(0);
    await expect(page.locator(".overview-foot[data-floating]")).toHaveCount(0);
  });

  test("Escape closes the form of a deploy asked for in the items, and the box stays closed under it", async ({
    page,
    sessions,
  }) => {
    const { sid } = await sessions.add({
      items: { "pr-41": { kind: "action", title: "Timetable 41" } },
    });
    await DeployQueue.of(page, (reply) => {
      const session = reply.sessions.find(({ id }) => id === sid);
      const [item] = (session?.items ?? []) as Record<string, unknown>[];
      const pull = { kind: "pr", url: pullUrl(41), deploy: { can: true } };
      changeSession(reply, sid, {
        takesMessages: true,
        messages: [],
        items: [{ ...item, ...pull }],
      });
    });
    const form = page.locator("#deploy-form");
    await page.goto(`/#${sid}`);
    await openMessageBox(page);
    await rowOf(page, "pr-41").dispatchEvent("click");
    await openedSheet(page)
      .getByRole("button", { name: "Deploy", exact: true })
      .tap();
    await expect(form).toBeVisible();
    await expect(messageButton(page)).toHaveAttribute("aria-expanded", "false");
    await page.keyboard.press("Escape");
    await expect(form).toBeHidden();
    await expectBoxClosed(page);

    await openMessageBox(page);
    await page.keyboard.press("Escape");
    await expectBoxClosed(page);
  });

  test("the deploys close the box and have no message button, with the sheet of an entry and without", async ({
    page,
    sessions,
  }) => {
    const { sid } = await sessions.add({ items: shelves() });
    const queue = await DeployQueue.of(page, (reply) =>
      changeSession(reply, sid, { takesMessages: true, messages: [] }),
    );
    queue.entries = [deployEntry(41)];
    const entry = page.locator("#deploy-entry");
    const goTo = (address: string) =>
      page.evaluate((hash) => (location.hash = hash), address);

    for (const address of ["deploys/ferry-41", "deploys"]) {
      await page.goto(`/#${sid}`);
      await openMessageBox(page);
      await goTo(address);
      await expect(page.locator("#deploys-place")).toBeVisible();
      await expect(messageButton(page)).toHaveCount(0);
      await expect(overviewFoot(page)).toHaveCount(0);
      if (address !== "deploys") {
        await expect(entry).toBeVisible();
        await page.keyboard.press("Escape");
        await expect(entry).toBeHidden();
        await expect(messageButton(page)).toHaveCount(0);
      }
      await goTo(sid);
      await expectBoxClosed(page);
    }
  });

  test("a session that goes on under a new id closes the box", async ({
    page,
    sessions,
  }) => {
    const scene = { items: shelves() };
    const [old, next] = await sessions.addAll([scene, scene]);
    const replies = await BoardReplies.of(page);
    replies.change((reply) => {
      reply.sessions = reply.sessions.filter(({ id }) => id !== next.sid);
      changeSession(reply, old.sid, { takesMessages: true, messages: [] });
    });
    await page.clock.install();
    await page.goto(`/#${old.sid}`);
    await openMessageBox(page);

    replies.change((reply) => {
      reply.sessions = reply.sessions.filter(({ id }) => id !== old.sid);
      changeSession(reply, next.sid, { takesMessages: true, messages: [] });
      reply.moved = { [old.sid]: next.sid };
    });
    await replies.read();
    await expect(page).toHaveURL(new RegExp(`#${next.sid}$`));
    await expect(messageButton(page)).toHaveAttribute("aria-expanded", "false");
  });

  test("a session that is ending closes the box and dims the button, which keeps the mark of a message left to the user alone", async ({
    page,
    sessions,
  }) => {
    const { sid } = await sessions.add({ items: shelves() });
    const delivery = await StandInDelivery.to(page, sid);
    await page.clock.install();
    await page.goto(`/#${sid}`);
    delivery.refusal = "The session is busy.";
    await send(page, "Count them again, please.");
    await openMessageBox(page);
    await field(page).fill("And the loans.");

    await delivery.startsEnding();
    const button = messageButton(page);
    await expect(button).toHaveAttribute("aria-expanded", "false");
    await expect(button).toHaveAttribute("aria-disabled", "true");
    await expect(button).toHaveAttribute("data-dimmed");
    await expect(mark(page)).toHaveAttribute("data-mark", "bad");
    await button.dispatchEvent("click");
    await expect(overviewFoot(page)).toHaveAttribute("data-floating", "closed");
  });

  test("a dimmed button carries no mark of a draft", async ({
    page,
    sessions,
  }) => {
    const { sid } = await sessions.add({ items: shelves() });
    const delivery = await StandInDelivery.to(page, sid);
    await page.clock.install();
    await page.goto(`/#${sid}`);
    await openMessageBox(page);
    await field(page).fill("Count them.");
    await closeMessageBox(page);
    await expect(mark(page)).toHaveAttribute("data-mark", "draft");

    await delivery.startsEnding();
    await expect(messageButton(page)).toHaveAttribute("data-dimmed");
    await expect(mark(page)).toHaveCount(0);
    await expect(messageButton(page)).not.toHaveAccessibleName(/draft/);
  });

  test("a text is there however the box was closed, and in Control's field", async ({
    page,
    sessions,
  }) => {
    const { sid } = await sessions.add({
      items: shelves(),
      initiative: INITIATIVE,
    });
    await StandInDelivery.to(page, sid);
    await page.goto(`/#${sid}`);
    await openMessageBox(page);
    await field(page).fill("Count them.");

    for (const [way, close] of [
      ["the close button", () => closeBoxButton(page).tap()],
      ["Escape", () => page.keyboard.press("Escape")],
      ["a tap outside", () => rowOf(page, "shelf-02").tap()],
      [
        "a change of place",
        async () => {
          await closeBoxButton(page).focus();
          await page.keyboard.press("2");
        },
      ],
    ] as const) {
      await close();
      await expectBoxClosed(page);
      await expect(mark(page), way).toHaveAttribute("data-mark", "draft");
      await expect(messageButton(page), way).toHaveAccessibleName(
        `${NAME}, a draft waits`,
      );
      await openMessageBox(page);
      await expect(field(page), way).toHaveValue("Count them.");
    }

    await closeMessageBox(page);
    await openPlace(page, "control");
    await expect(controlField(page)).toHaveValue("Count them.");
    const button = messageButton(page);
    await expect(overviewFoot(page)).toHaveCount(0);
    await expect(mark(page)).toHaveCount(0);
    await expect(button).toHaveAccessibleName(NAME);
    await expect(button).not.toHaveAttribute("aria-expanded");
    await expect(button).toHaveAttribute("aria-controls", "control-message");
    await button.tap();
    await expect(controlField(page)).toBeFocused();
    await expect(overviewFoot(page)).toHaveCount(0);
  });

  test("the closed button tells of a message that did not arrive, and the box holds it", async ({
    page,
    sessions,
  }) => {
    const { sid } = await sessions.add({ items: shelves() });
    const delivery = await StandInDelivery.to(page, sid);
    await page.clock.install();
    await page.goto(`/#${sid}`);
    const button = messageButton(page);

    await openMessageBox(page);
    await field(page).fill("Count them.");
    await closeMessageBox(page);
    const draft = await rectangleOf(mark(page));
    await expect(mark(page)).toHaveText("");

    await send(page, "Count them.");
    await expect(mark(page)).toHaveCount(0);

    const live = overviewFoot(page).locator(".sent-messages");
    await delivery.becomes("unconfirmed");
    await expect(live).toContainText("Sent, not confirmed.");
    expect(
      await live.evaluate((element) => element.closest("[inert]") === null),
      "a screen reader is told",
    ).toBe(true);
    await expect(live.locator(".sent-message-actions")).toHaveAttribute(
      "inert",
      "",
    );
    await expect(mark(page)).toHaveAttribute("data-mark", "warn");
    await expect(button).toHaveAccessibleName(
      `${NAME}, a message is not confirmed`,
    );

    delivery.refusal = "The session is busy.";
    await send(page, "And the loans.");
    await expect(mark(page)).toHaveAttribute("data-mark", "bad");
    await expect(mark(page)).toHaveText("!");
    expect((await rectangleOf(mark(page))).width).toBeCloseTo(14, 0);
    expect(draft.width).toBeCloseTo(10, 0);
    await expect(button).toHaveAccessibleName(
      `${NAME}, a message was not delivered`,
    );
    await openMessageBox(page);
    await expect(overviewFoot(page)).toContainText("Could not deliver.");
  });

  test.describe("for a session that takes no messages", () => {
    test.use({ viewport: PHONES[0] });
    const LINE = "Takes no messages from the board.";

    for (const isWide of [false, true])
      test(`the dimmed button opens the reason and the way to Control${isWide ? ", in a wide font too" : ""}`, async ({
        page,
        sessions,
      }) => {
        const { sid } = await sessions.add({ items: shelves() });
        const delivery = await StandInDelivery.to(page, sid);
        await page.clock.install();
        await page.goto(`/#${sid}`);
        if (isWide) await useWideFont(page);
        await openMessageBox(page);
        await field(page).fill("Count them.");
        await closeMessageBox(page);
        await delivery.stopsTaking();

        const button = messageButton(page);
        await expect(button).toHaveAttribute("data-dimmed");
        await expect(button).not.toHaveAttribute("aria-disabled");
        await expect(button).toHaveAccessibleName(`Messages: ${LINE}`);
        await expect(mark(page)).toHaveCount(0);
        await expect(overviewFoot(page)).toHaveCSS("opacity", "0");
        await expect(overviewFoot(page)).toHaveCSS("pointer-events", "none");

        await openMessageBox(page);
        const line = overviewFoot(page).locator(".overview-foot-line");
        await expect(line).toContainText(LINE);
        await expect(field(page)).toHaveCount(0);
        await expect(closeBoxButton(page)).toBeFocused();
        const whole = await rectangleOf(overviewFoot(page));
        const toControl = line.getByRole("button", { name: "Open Control" });
        for (const part of [line, toControl]) {
          const { left, right } = await rectangleOf(part);
          expect(left).toBeGreaterThanOrEqual(whole.left);
          expect(right).toBeLessThanOrEqual(whole.right);
        }
        await toControl.tap();
        await expect(placeButton(page, "control")).toHaveAttribute(
          "aria-current",
          "true",
        );
      });

    test.describe("on a wide phone", () => {
      test.use({ viewport: PHONES[1] });

      test("the reason stands beside the close button, and the way to Control ends the box", async ({
        page,
        sessions,
      }) => {
        const { sid } = await sessions.add({ items: shelves() });
        const delivery = await StandInDelivery.to(page, sid);
        await page.clock.install();
        await page.goto(`/#${sid}`);
        await expect(messageButton(page)).toBeVisible();
        await delivery.stopsTaking();
        await expect(messageButton(page)).toHaveAttribute("data-dimmed");
        await openMessageBox(page);

        const line = overviewFoot(page).locator(".overview-foot-line");
        await expect(line).toContainText(LINE);
        const reasonLeft = await line.evaluate((element) => {
          const range = document.createRange();
          range.selectNodeContents(element.firstChild!);
          return range.getBoundingClientRect().left;
        });
        const close = await rectangleOf(closeBoxButton(page));
        const whole = await rectangleOf(overviewFoot(page));
        const toControl = await rectangleOf(
          line.getByRole("button", { name: "Open Control" }),
        );
        expect(reasonLeft - close.right).toBeCloseTo(8, 0);
        expect(whole.right - toControl.right).toBeCloseTo(
          close.left - whole.left,
          0,
        );
      });
    });

    test("a message that did not arrive marks the button", async ({
      page,
      sessions,
    }) => {
      const { sid } = await sessions.add({ items: shelves() });
      const delivery = await StandInDelivery.to(page, sid);
      await page.clock.install();
      await page.goto(`/#${sid}`);
      delivery.refusal = "The session is busy.";
      await send(page, "Count them.");
      await delivery.stopsTaking();

      await expect(messageButton(page)).toHaveAttribute("data-dimmed");
      await expect(mark(page)).toHaveAttribute("data-mark", "bad");
      await expect(messageButton(page)).toHaveAccessibleName(
        `${NAME}, a message was not delivered`,
      );
    });
  });

  test.describe("the motion", () => {
    test.beforeEach(async ({ page, sessions }) => {
      const { sid } = await sessions.add({ items: shelves() });
      await StandInDelivery.to(page, sid);
      await page.emulateMedia({ reducedMotion: "no-preference" });
      await page.goto(`/#${sid}`);
      await expect(messageButton(page)).toBeVisible();
    });

    /** Presses a button and reads the transitions that this starts in the box and the row. */
    const transitionsOfPress = (page: Page, button: string) =>
      page.evaluate((button) => {
        document.querySelector<HTMLElement>(button)!.click();
        return document
          .getAnimations()
          .filter(
            (animation): animation is CSSTransition =>
              animation instanceof CSSTransition,
          )
          .flatMap((transition) => {
            const effect = transition.effect as KeyframeEffect;
            const id = effect.target?.id;
            return id &&
              ["message-foot", "places-bar", "message-button"].includes(id)
              ? [
                  {
                    id,
                    property: transition.transitionProperty,
                    end: Number(effect.getComputedTiming().endTime),
                    easing: effect.getTiming().easing,
                  },
                ]
              : [];
          });
      }, button);

    /** Times of the motion, close together, from its start to past its end. */
    const TIMES = Array.from({ length: 51 }, (_, step) => 5 * step);

    /** Presses a button, and tells at each time of the motion how each part is drawn. */
    const drawnAt = (page: Page, button: string, times: number[]) =>
      page.evaluate(
        ([button, times]) => {
          document.querySelector<HTMLElement>(button)!.click();
          const transitions = document
            .getAnimations()
            .filter((animation) => animation instanceof CSSTransition);
          for (const transition of transitions) transition.pause();
          const strongest = (selector: string) =>
            Math.max(
              ...[...document.querySelectorAll(selector)].map((element) =>
                Number(getComputedStyle(element).opacity),
              ),
            );
          const drawn = times.map((time) => {
            for (const transition of transitions) transition.currentTime = time;
            const box = strongest("#message-foot");
            return {
              time,
              box,
              boxControls:
                box * strongest(".message-close, .overview-foot .message-box"),
              row: strongest("#places-bar, #message-button"),
              barTransform: getComputedStyle(
                document.getElementById("places-bar")!,
              ).transform,
            };
          });
          for (const transition of transitions) transition.finish();
          return drawn;
        },
        [button, times] as const,
      );

    test("never draws the controls of the box and those of the row at once", async ({
      page,
    }) => {
      for (const [button, atEnd] of [
        ["#message-button", { box: 1, boxControls: 1, row: 0 }],
        [".message-close", { box: 0, boxControls: 0, row: 1 }],
      ] as const) {
        const drawn = await drawnAt(page, button, TIMES);
        expect
          .soft(
            drawn.filter(
              ({ boxControls, row }) => Math.min(boxControls, row) > 0.1,
            ),
            `after a press of ${button}`,
          )
          .toEqual([]);
        expect(drawn.at(-1)).toMatchObject(atEnd);
        await atRest(overviewFoot(page));
        await atRest(page.locator("#places-row"));
      }
    });

    test("hides the list behind the box from the first quarter of the opening on", async ({
      page,
    }) => {
      const [{ box }] = await drawnAt(page, "#message-button", [60]);
      expect(box).toBe(1);
    });

    test("fades and grows the box, and fades the row, within the tokens' times", async ({
      page,
    }) => {
      const tokens = await page.evaluate(() => {
        const style = getComputedStyle(document.documentElement);
        const value = (name: string) => style.getPropertyValue(name).trim();
        return {
          in: parseFloat(value("--motion-reveal-in")),
          out: parseFloat(value("--motion-reveal-out")),
          easing: value("--motion-reveal-ease"),
        };
      });

      for (const [button, whole] of [
        ["#message-button", tokens.in],
        [".message-close", tokens.out],
      ] as const) {
        const transitions = await transitionsOfPress(page, button);
        expect(
          transitions.map(({ id, property }) => `${id} ${property}`).sort(),
        ).toEqual([
          "message-button opacity",
          "message-foot opacity",
          "message-foot transform",
          "places-bar opacity",
        ]);
        for (const { id, property, end, easing } of transitions) {
          if (property === "transform") expect(end, id).toBe(whole);
          else expect(end, id).toBeLessThan(whole);
          expect(easing, id).toBe(tokens.easing);
        }
        await expect(bar(page)).toHaveCSS("transform", "none");
        await atRest(overviewFoot(page));
        await atRest(bar(page));
      }
    });

    test("leaves the bar in its shape all the way", async ({ page }) => {
      for (const button of ["#message-button", ".message-close"]) {
        const drawn = await drawnAt(page, button, TIMES);
        expect(
          [...new Set(drawn.map(({ barTransform }) => barTransform))],
          `after a press of ${button}`,
        ).toEqual(["none"]);
        await atRest(overviewFoot(page));
        await atRest(page.locator("#places-row"));
      }
    });

    test("turns back from where it is when the box is closed while it opens", async ({
      page,
    }) => {
      const { closed, atPress, after } = await page.evaluate(async () => {
        const box = document.getElementById("message-foot")!;
        const size = () => new DOMMatrix(getComputedStyle(box).transform).a;
        const closed = size();
        document.getElementById("message-button")!.click();
        /* Held, since a transition that has just begun may stand at its start for several frames. */
        for (const transition of box.getAnimations()) {
          transition.pause();
          transition.currentTime = 60;
        }
        const atPress = size();
        document.querySelector<HTMLElement>(".message-close")!.click();
        const after = [size()];
        while (box.getAnimations().length > 0) {
          await new Promise(requestAnimationFrame);
          after.push(size());
        }
        return { closed, atPress, after };
      });
      expect(atPress, "partly open at the press").toBeGreaterThan(closed);
      expect(atPress, "partly open at the press").toBeLessThan(1);
      expect(after[0], "right after the press").toBeCloseTo(atPress, 3);
      expect(after, "only ever smaller").toEqual(
        after.toSorted((one, other) => other - one),
      );
      expect(after.at(-1)).toBe(closed);
      await expect(overviewFoot(page)).toHaveCSS("opacity", "0");
    });

    test("does not run where less of it is asked for", async ({ page }) => {
      await page.emulateMedia({ reducedMotion: "reduce" });
      expect(await transitionsOfPress(page, "#message-button")).toEqual([]);
      await expect(overviewFoot(page)).toHaveCSS("opacity", "1");
    });
  });

  for (const scheme of ["light", "dark"] as const)
    test(`the button's icon and marks stand out from its body in the ${scheme} scheme`, async ({
      page,
      sessions,
    }) => {
      const { sid } = await sessions.add({ items: shelves() });
      const delivery = await StandInDelivery.to(page, sid);
      await page.emulateMedia({ colorScheme: scheme });
      await page.clock.install();
      await page.goto(`/#${sid}`);
      /* The body lets through what is under it, so it is held against the darkest and the lightest
         there can be. */
      const expectStandsOut = async (
        what: string,
        of: "color" | "backgroundColor",
        selector: string,
      ) => {
        const { body, drawn } = await page.evaluate(
          ([selector, of]) => ({
            body: getComputedStyle(document.getElementById("places-bar")!)
              .backgroundColor,
            drawn: getComputedStyle(document.querySelector(selector)!)[
              of as "color"
            ],
          }),
          [selector, of],
        );
        for (const behind of [0, 255])
          expect
            .soft(contrast(drawn, body, behind), `${what} over ${behind}`)
            .toBeGreaterThanOrEqual(3);
      };

      await expect(messageButton(page)).toBeVisible();
      await expectStandsOut("the icon", "color", "#message-button");
      await openMessageBox(page);
      await field(page).fill("Count them.");
      await closeMessageBox(page);
      await expectStandsOut(
        "the draft's mark",
        "backgroundColor",
        ".message-mark",
      );

      await send(page, "Count them.");
      await delivery.becomes("unconfirmed");
      await expect(mark(page)).toHaveAttribute("data-mark", "warn");
      await expectStandsOut("the warning", "backgroundColor", ".message-mark");

      delivery.refusal = "The session is busy.";
      await send(page, "And the loans.");
      await expect(mark(page)).toHaveAttribute("data-mark", "bad");
      await expectStandsOut("the failure", "backgroundColor", ".message-mark");

      await delivery.stopsTaking();
      await expect(messageButton(page)).toHaveAttribute("data-dimmed");
      await expectStandsOut("the dimmed icon", "color", "#message-button");
    });

  test("the button has the bar's border in forced colours", async ({
    page,
    sessions,
  }) => {
    const { sid } = await sessions.add({ items: shelves() });
    await page.emulateMedia({ forcedColors: "active" });
    await page.goto(`/#${sid}`);
    for (const part of [bar(page), messageButton(page)]) {
      await expect(part).toHaveCSS("border-top-width", "1px");
      await expect(part).toHaveCSS("border-top-style", "solid");
    }
  });
});

/** The WCAG contrast of an opaque colour against a translucent body over a grey. */
function contrast(colour: string, body: string, behind: number): number {
  const channels = (css: string) => css.match(/[\d.]+/g)!.map(Number);
  const [red, green, blue, alpha = 1] = channels(body);
  const under = [red, green, blue].map(
    (channel) => alpha * channel + (1 - alpha) * behind,
  );
  const luminance = (rgb: number[]) => {
    const [r, g, b] = rgb.map((channel) => {
      const share = channel / 255;
      return share <= 0.04045
        ? share / 12.92
        : ((share + 0.055) / 1.055) ** 2.4;
    });
    return 0.2126 * r + 0.7152 * g + 0.0722 * b;
  };
  const [darker, lighter] = [
    luminance(channels(colour).slice(0, 3)),
    luminance(under),
  ].sort((a, b) => a - b);
  return (lighter + 0.05) / (darker + 0.05);
}
