import type { Locator } from "@playwright/test";

import { menuButton, openSessionMenu, sessionMenu } from "./navigation";
import { closeSheet, openedSheet, openItem, rowOf } from "./overview";
import { openSettings, settingsSheet } from "./settings";
import { rectangleOf, scrollOf } from "./support/geometry";
import { expect, test } from "./support/test";

/**
 * Closes the open sheet with Escape and opens it again with `opener`, or with the key of the
 * shortcuts, before the browser sends the `close` event of the first dialog. Both presses are made
 * in the page, because one from outside may come after that event. Returns once the page has handled
 * the event and has drawn.
 */
async function reopenAtOnce(sheet: Locator, opener: Locator | null) {
  return sheet.evaluate(
    async (element, opener) => {
      const dialog = element as HTMLDialogElement;
      const press = (key: string) =>
        document.dispatchEvent(new KeyboardEvent("keydown", { key }));
      const frame = () => new Promise(requestAnimationFrame);
      /* Its callback runs after the redraw that closes the dialog and before any event. */
      const closed = new Promise<boolean>((resolve) =>
        new MutationObserver((_, observer) => {
          observer.disconnect();
          resolve(!dialog.open);
        }).observe(dialog, { attributeFilter: ["open"] }),
      );
      /* Capturing, so that it comes before the page's own listener. */
      const openAtEvent = new Promise<boolean>((resolve) =>
        dialog.addEventListener("close", () => resolve(dialog.open), {
          capture: true,
          once: true,
        }),
      );

      press("Escape");
      const closedBetween = await closed;
      if (opener) (opener as HTMLElement).click();
      else press("?");
      const openAgain = await openAtEvent;
      await frame();
      await frame();
      return { closedBetween, openAgain };
    },
    opener && (await opener.elementHandle()),
  );
}

/** The kind, the name of the item with its copy mark, and "Close" stand side by side in one row, and
 * of them only the name is cut. */
async function expectHeadInOneRow(sheet: Locator): Promise<void> {
  const head = sheet.locator(".pane-head");
  const close = head.getByRole("button", { name: "Close", exact: true });
  const name = head.locator(".idc-text");
  const copyMark = head.locator(".idc > .icon");
  for (const whole of [close, copyMark])
    await expect(whole).toBeInViewport({ ratio: 1 });

  const box = await rectangleOf(head);
  const padding = await head.evaluate((element) => {
    const { paddingTop, paddingBottom } = getComputedStyle(element);
    return parseFloat(paddingTop) + parseFloat(paddingBottom);
  });
  const closeBox = await rectangleOf(close);
  expect(closeBox.height).toBeGreaterThanOrEqual(44);
  expect(box.height).toBeLessThanOrEqual(closeBox.height + padding + 0.5);

  let end = box.left;
  for (const part of [head.locator(".sheet-kind"), name, copyMark, close]) {
    const { left, right, width } = await rectangleOf(part);
    expect(width).toBeGreaterThan(0);
    expect(left).toBeGreaterThanOrEqual(end - 0.5);
    end = right;
  }
  expect(end).toBeLessThanOrEqual(box.right + 0.5);

  const kind = await scrollOf(head.locator(".sheet-kind"));
  expect(kind.width).toBeLessThanOrEqual(kind.visibleWidth);
  const said = await scrollOf(name);
  expect(said.width, "the name is cut").toBeGreaterThan(said.visibleWidth);
}

test("a sheet that is opened again right after it was closed stays open", async ({
  page,
  isMobile,
  sessions,
}) => {
  const item = "opening-hours-of-every-branch-over-the-winter-holidays";
  const { sid } = await sessions.add({
    items: {
      [item]: { kind: "action", title: "Confirm the opening hours" },
    },
  });
  await page.goto(`/#${sid}`);

  const staysOpen = (name: string, sheet: Locator, opener: Locator | null) =>
    test.step(name, async () => {
      await expect(sheet).toBeVisible();
      expect
        .soft(await reopenAtOnce(sheet, opener), `${name}: the two presses`)
        .toEqual({ closedBetween: true, openAgain: true });
      expect
        .soft(await sheet.isVisible(), `${name}: in sight after the event`)
        .toBe(true);
      await page.keyboard.press("Escape");
      await expect(sheet).toBeHidden();
    });

  if (isMobile) await page.setViewportSize({ width: 375, height: 667 });
  const opened = await openItem(page, item);
  if (isMobile) await expectHeadInOneRow(opened);
  await staysOpen("the opened row", openedSheet(page), rowOf(page, item));

  /* The menu is a sheet on a phone alone, and the shortcuts are a desk's. */
  if (isMobile) {
    await openSessionMenu(page);
    await staysOpen("the session menu", sessionMenu(page), menuButton(page));
  } else {
    await page.keyboard.press("?");
    await staysOpen("the shortcuts", page.locator("#shortcuts"), null);
  }

  await openSettings(page, isMobile);
  await staysOpen(
    "the settings",
    settingsSheet(page),
    page.locator("#settings-open"),
  );
});

test("a sheet on a phone lies over the bar of the places, with its buttons in reach", async ({
  page,
  isMobile,
  sessions,
}) => {
  test.skip(!isMobile, "the bar of the places is a phone's");
  const { sid } = await sessions.add({
    items: {
      "loan-period": {
        kind: "decision",
        title: "How long is a loan?",
        options: [{ label: "Four weeks" }, { label: "Six weeks" }],
      },
    },
  });
  await page.setViewportSize({ width: 375, height: 667 });
  await page.goto(`/#${sid}`);
  const bar = await rectangleOf(page.locator("#places-bar"));
  expect(bar.height, "the bar's height").toBeGreaterThan(0);

  const sheet = await openItem(page, "loan-period");

  expect
    .soft((await rectangleOf(sheet)).bottom, "the lower edge")
    .toBeCloseTo(667, 0);
  /* A hit on the dialog itself would only be the dimmed page. */
  expect(
    await sheet
      .locator(".sheet-box")
      .evaluate(
        (box, { x, y }) => box.contains(document.elementFromPoint(x, y)),
        {
          x: (bar.left + bar.right) / 2,
          y: (bar.top + bar.bottom) / 2,
        },
      ),
    "what the sheet holds covers the bar",
  ).toBe(true);

  const buttons = await sheet.locator(".pane-foot").getByRole("button").all();
  expect(buttons.length).toBeGreaterThan(0);
  for (const button of buttons) {
    await expect(button).toBeInViewport({ ratio: 1 });
    expect(
      await button.evaluate((element) => {
        const { left, top, width, height } = element.getBoundingClientRect();
        return element.contains(
          document.elementFromPoint(left + width / 2, top + height / 2),
        );
      }),
      "a press on the button's middle reaches it",
    ).toBe(true);
  }
});

test("a sheet opens at its top, wherever it was scrolled to when it was closed", async ({
  page,
  sessions,
}) => {
  const report = (title: string) => ({
    kind: "report",
    title,
    body: "Every shelf was counted twice.\n\n".repeat(80),
  });
  const { sid } = await sessions.add({
    items: {
      "shelf-count": report("The shelves are counted"),
      "card-count": report("The cards are counted"),
    },
  });
  await page.goto(`/#${sid}`);

  const body = openedSheet(page).locator(".pane-body");
  const scrollDownAndClose = async () => {
    await body.evaluate((element) =>
      element.scrollTo({ top: 600, behavior: "instant" }),
    );
    expect((await scrollOf(body)).top).toBe(600);
    await closeSheet(page);
  };
  await openItem(page, "shelf-count");
  await scrollDownAndClose();

  for (const item of ["card-count", "card-count"]) {
    const sheet = await openItem(page, item);
    expect((await scrollOf(body)).top, `${item}: the scroll`).toBe(0);
    await expect(sheet.locator(".sheet-title")).toBeInViewport({ ratio: 1 });
    await scrollDownAndClose();
  }
});
