import type { Page } from "@playwright/test";

import { backToList } from "./navigation";
import { hold, listsScroller, rowOf, scrollRowTo, shelves } from "./overview";
import {
  ADDRESS,
  answerAddresses,
  openSettings,
  settingsButton,
  settingsSheet,
} from "./settings";
import { rectangleOf, scrollOf } from "./support/geometry";
import { standInPermission } from "./support/notification-permission";
import { expect, test } from "./support/test";
import { useWideFont } from "./support/wide-font";

/** The head of the sessions column is one line where its parts fit, and otherwise two lines with
 * room around each. How wide the parts are depends on the machine's fonts. */
async function expectHeadTidy(page: Page): Promise<"one line" | "wrapped"> {
  const measured = await page.locator("#start-bar").evaluate((head) => {
    const style = getComputedStyle(head);
    const title = head.querySelector("h2")!;
    const group = title.nextElementSibling!;
    const buttons = [...group.children].map((button) =>
      button.getBoundingClientRect(),
    );
    /* Each part's own width, so that a wrapped head cannot look as if it fits. */
    const need =
      title.getBoundingClientRect().width +
      parseFloat(style.columnGap) +
      buttons.reduce((sum, button) => sum + button.width, 0) +
      parseFloat(getComputedStyle(group).columnGap) * (buttons.length - 1);
    const outer = head.getBoundingClientRect();
    const heading = title.getBoundingClientRect();
    const lower = group.getBoundingClientRect();
    return {
      need,
      room:
        head.clientWidth -
        parseFloat(style.paddingLeft) -
        parseFloat(style.paddingRight),
      height: outer.height,
      offCentre: Math.abs(
        heading.top + heading.bottom - lower.top - lower.bottom,
      ),
      above: heading.top - outer.top,
      between: lower.top - heading.bottom,
      below: outer.bottom - lower.bottom,
      beyond: lower.right - (outer.right - parseFloat(style.paddingRight)),
      sizes: buttons.map(({ width, height }) => ({ width, height })),
    };
  });
  const { need, room, sizes } = measured;
  const message = `the head needs ${need} px and has room for ${room} px`;
  const [start, settings, close] = sizes;
  expect(settings.height, "the buttons' height").toBe(start.height);
  expect(settings.width, "the settings button's width").toBe(settings.height);
  expect(close.height, "the close button's height").toBe(start.height);
  expect(close.width, "the close button's width").toBe(close.height);
  expect(measured.beyond, message).toBeLessThanOrEqual(0.5);
  if (need <= room) {
    expect(measured.height, message).toBe(48);
    expect(measured.offCentre, message).toBeLessThanOrEqual(1);
    return "one line";
  }
  for (const side of ["above", "between", "below"] as const)
    expect(measured[side], `${side}: ${message}`).toBeGreaterThanOrEqual(7.5);
  return "wrapped";
}

test("at the desk the settings open over the page, which takes no key meanwhile", async ({
  page,
  sessions,
  isMobile,
}) => {
  test.skip(isMobile, "a phone has no sessions column");
  await standInPermission(page);
  await page.route(/\/api\/push$/, (route) =>
    route.fulfill({
      json: {
        on: false,
        reason: "it is set to off",
        maySubscribe: false,
        reasonNot: "push notifications are off",
      },
    }),
  );
  await answerAddresses(page);
  const [{ sid }] = await sessions.addAll([{ items: shelves(3) }, {}]);
  await page.goto(`/#${sid}`);
  const address = new RegExp(`#${sid}$`);
  const column = page.locator("#sessions");
  const button = settingsButton(page);
  const sheet = settingsSheet(page);
  const cursor = rowOf(page, "shelf-02");

  await expect(rowOf(page, "shelf-01")).toBeVisible();
  await page.keyboard.press("j");
  await page.keyboard.press("j");
  await expect(cursor).toBeFocused();
  await expect(button).toHaveText("");

  await button.click();

  await expect(sheet.locator("#notify input.switch")).toHaveCount(3);
  await expect(sheet.locator("#reach")).toContainText(ADDRESS.address);
  await expect(
    sheet.getByRole("button", { name: "Keyboard shortcuts", exact: true }),
  ).toBeVisible();
  await expect(column.locator("#notify, #reach, #key-list")).toHaveCount(0);
  await expect(column.getByText(ADDRESS.address)).toHaveCount(0);
  const closeButton = sheet.getByRole("button", { name: "Close", exact: true });
  await expect(closeButton).toBeVisible();
  await expect(
    sheet.getByRole("button", { name: "Sessions", exact: true }),
  ).toBeHidden();

  const closings = [
    () => closeButton.click(),
    () => page.keyboard.press("Escape"),
    /* The dimmed page, well beside the panel. */
    () => page.mouse.click(20, 20),
  ];
  for (const [index, close] of closings.entries()) {
    if (index > 0) await button.click();
    await expect(sheet).toBeVisible();
    await close();
    await expect(sheet).toBeHidden();
    await expect(button).toBeFocused();
  }

  await button.click();
  const toggle = sheet
    .locator("#notify")
    .getByLabel("Something needs you", { exact: true });
  await toggle.click();
  await expect(toggle).toBeChecked();
  await expect(toggle).toBeEnabled();
  await toggle.focus();
  for (const key of ["j", "k", "h", "l", "/"]) {
    await page.keyboard.press(key);
    await expect(page, `${key} keeps the session`).toHaveURL(address);
    await expect(cursor, `${key} keeps the cursor`).toHaveAttribute(
      "tabindex",
      "0",
    );
  }
  /* A checkbox is turned by Space alone. */
  for (const [key, checked] of [
    ["Space", false],
    ["Enter", false],
    ["Space", true],
  ] as const) {
    await page.keyboard.press(key);
    await expect(toggle, key).toBeChecked({ checked });
    await expect(toggle, key).toBeEnabled();
  }
  await expect(toggle).toBeFocused();
  await expect(page).toHaveURL(address);
  await expect(cursor).toHaveAttribute("tabindex", "0");
  /* No action is ticked. */
  await expect(page.locator("#items-needs [data-item]")).toHaveCount(3);
  await expect(page.locator("#q")).not.toBeFocused();

  await page.keyboard.press("Escape");
  await page.setViewportSize({ width: 1000, height: 900 });
  await button.click();

  await expect(sheet).toBeVisible();
  const { width, height } = await rectangleOf(sheet);
  expect(width).toBeLessThanOrEqual(480);
  expect(height).toBeLessThanOrEqual(0.85 * 900);

  await page.keyboard.press("Escape");
  await page.setViewportSize({ width: 1400, height: 900 });
  /* The narrower window had the sessions as a rail, which has no head to measure. */
  await expect(page.locator("#sessions-close")).toBeVisible();
  const handle = page.locator("#sessions-handle");
  for (const font of ["the page's own font", "a wide font"]) {
    if (font === "a wide font") await useWideFont(page);
    await test.step(`the column's head, at its first width, in ${font}`, () =>
      expectHeadTidy(page));
    await handle.press("Home");
    await expect.poll(async () => (await rectangleOf(column)).width).toBe(184);
    await test.step(`the column's head, at its narrowest, in ${font}`, async () => {
      expect(await expectHeadTidy(page), "lines of the head").toBe("wrapped");
    });
    await handle.press("Enter");
  }
});

test("on a phone the settings fill the screen, and one Escape closes one thing", async ({
  page,
  sessions,
  isMobile,
}) => {
  test.skip(!isMobile, "the desk has no sessions page");
  await page.setViewportSize({ width: 375, height: 667 });
  const [{ sid }] = await sessions.addAll(
    Array.from({ length: 20 }, () => ({})),
  );
  await page.goto(`/#${sid}`);
  const scroller = listsScroller(page, "phone");
  const list = page.locator("#tabs");
  const button = settingsButton(page);
  const sheet = settingsSheet(page);
  await backToList(page);
  await expect(page.locator("#notify, #reach, #key-list")).toHaveCount(0);
  await scrollRowTo(scroller, list.locator("[id^='tab-']").nth(10), 250);
  const { top: place } = await scrollOf(scroller);
  expect(place, "the list is scrolled").toBeGreaterThan(0);

  await openSettings(page, isMobile);

  await expect(sheet).toBeVisible();
  expect(await rectangleOf(sheet)).toMatchObject({
    left: 0,
    top: 0,
    width: 375,
    height: 667,
  });
  await expect(
    sheet.getByRole("button", { name: "Sessions", exact: true }),
  ).toBeVisible();
  await expect(
    sheet.getByRole("button", { name: "Close", exact: true }),
  ).toBeHidden();

  await page.keyboard.press("Escape");

  await expect(sheet).toBeHidden();
  await expect(list).toBeVisible();
  await expect(button).toBeFocused();

  await page.keyboard.press("Escape");

  await expect(list).toBeVisible();
  const { top } = await scrollOf(scroller);
  expect(Math.abs(top - place), "the page keeps its place").toBeLessThanOrEqual(
    1,
  );
});

test("on a narrow phone the remark of an address is read whole, over more than one line", async ({
  page,
  isMobile,
}) => {
  test.skip(!isMobile, "the remark fits one line in the desk's panel");
  await page.setViewportSize({ width: 320, height: 568 });
  await page.route(/\/api\/addresses$/, (route) =>
    route.fulfill({
      json: {
        addresses: [{ ...ADDRESS, class: "tailnet" }],
        publicAddressesAllowed: false,
        wildcardConfigured: false,
      },
    }),
  );
  await page.goto("/");
  await openSettings(page, isMobile);

  const line = settingsSheet(page).locator("#reach .grouped-line");
  const words = line.locator(".grouped-line-words");
  await expect(words).toHaveText(
    "tailnet address, reachable wherever that network reaches",
  );
  const lineHeight = await line.evaluate((element) =>
    parseFloat(getComputedStyle(element).lineHeight),
  );
  const said = await rectangleOf(words);
  expect(said.height, "more than one line").toBeGreaterThan(1.5 * lineHeight);
  expect(said.bottom).toBeLessThanOrEqual(
    (await rectangleOf(line)).bottom + 0.5,
  );
});

test("the warning of how widely the board listens is in sight without the settings", async ({
  page,
  isMobile,
}) => {
  await answerAddresses(page, { wildcardConfigured: true });
  await page.goto("/");
  const warnings = page.locator("#board-warnings");
  const sheet = settingsSheet(page);

  await expect(warnings).toBeVisible();
  await expect(warnings).toContainText("The board listens on every network");
  await expect(sheet).toBeHidden();

  /* A touch screen offers no phone link. */
  if (isMobile) return;
  await openSettings(page, isMobile);
  const open = sheet.getByRole("button", {
    name: "Open on phone",
    exact: true,
  });
  const panel = sheet.locator("#phone-panel");
  await open.click();
  await expect(panel).toBeVisible();

  await page.keyboard.press("Escape");

  await expect(panel).toBeHidden();
  await expect(sheet).toBeVisible();
  await expect(open).toBeFocused();

  await page.keyboard.press("Escape");

  await expect(sheet).toBeHidden();
  await expect(settingsButton(page)).toBeFocused();
});

test("the settings open while the board is still being read", async ({
  page,
  isMobile,
}) => {
  const release = await hold(page, /\/api\/board(?:\?|$)/);
  await page.goto("/");
  const newSession = page.locator("#start-open");

  await openSettings(page, isMobile);

  await expect(settingsSheet(page)).toBeVisible();
  await expect(newSession).toBeHidden();

  release();
  await expect(newSession).toBeVisible();
});

const choiceOf = (page: Page, group: "Theme" | "Corners", name: string) =>
  settingsSheet(page)
    .getByRole("group", { name: group, exact: true })
    .getByRole("radio", { name, exact: true });

/** The chosen look as the root carried it when the body got its first element. */
const firstLook = (page: Page) =>
  page.evaluate(
    () => (window as unknown as { firstLook: unknown }).firstLook ?? null,
  );

test(
  "a theme and corners apply at once, stay on their device and are there before anything is painted",
  { tag: "@any-size" },
  async ({ page, openPage }) => {
    await page.addInitScript(() => {
      const observer = new MutationObserver(() => {
        if (!document.body?.firstElementChild) return;
        observer.disconnect();
        const root = document.documentElement;
        Object.assign(window, {
          firstLook: {
            theme: root.getAttribute("data-theme"),
            corners: root.getAttribute("data-corners"),
          },
        });
      });
      observer.observe(document, { childList: true, subtree: true });
    });
    const root = page.locator("html");
    await page.goto("/");
    await expect(root).toHaveAttribute("data-corners", "soft");
    await expect(root).not.toHaveAttribute("data-theme");
    /* The desk has no bar of the places, so its corners are read where they are set. */
    const placesRadius = () =>
      root.evaluate((element) =>
        getComputedStyle(element).getPropertyValue("--places-radius").trim(),
      );
    expect(await placesRadius()).toBe("28px");

    await openSettings(page, false);
    await choiceOf(page, "Theme", "Dark").check();
    await choiceOf(page, "Corners", "Square").check();

    await expect(root).toHaveAttribute("data-theme", "dark");
    await expect(root).toHaveAttribute("data-corners", "square");
    expect(await placesRadius()).toBe("6px");

    const other = await openPage(test.info().project.use);
    const otherRoot = other.locator("html");
    await other.goto("/");
    await expect(otherRoot).toHaveAttribute("data-corners", "soft");
    await expect(otherRoot).not.toHaveAttribute("data-theme");
    await openSettings(other, false);
    await choiceOf(other, "Theme", "Light").check();
    await expect(otherRoot).toHaveAttribute("data-theme", "light");

    await page.reload();

    expect(await firstLook(page)).toEqual({
      theme: "dark",
      corners: "square",
    });
    await openSettings(page, false);
    await expect(choiceOf(page, "Theme", "Dark")).toBeChecked();
    await expect(choiceOf(page, "Corners", "Square")).toBeChecked();
  },
);

test("the shortcuts opened from the settings lead back to the page in one step", async ({
  page,
  isMobile,
}) => {
  test.skip(isMobile, "a touch screen is offered no shortcuts");
  await page.goto("/");
  const sheet = settingsSheet(page);
  const shortcuts = page.locator("#shortcuts");

  for (const [name, back] of [
    ["a step back", () => page.goBack()],
    ["Escape", () => page.keyboard.press("Escape")],
  ] as const)
    await test.step(name, async () => {
      await openSettings(page, isMobile);
      await sheet
        .getByRole("button", { name: "Keyboard shortcuts", exact: true })
        .click();
      await expect(shortcuts).toBeVisible();
      await expect(sheet).toBeHidden();

      await back();

      await expect(shortcuts).toBeHidden();
      await expect(sheet).toBeHidden();
      await expect(settingsButton(page)).toBeFocused();
    });
});

test("the sizes of the settings go by the input, not by the size of the window", async ({
  page,
  isMobile,
}) => {
  await standInPermission(page);
  /* A touch screen in a wide window, a mouse in one as small as a phone's. */
  await page.setViewportSize(
    isMobile ? { width: 1200, height: 800 } : { width: 375, height: 667 },
  );
  await page.goto("/");
  /* Here the mouse has the window with one view at a time, and the touch screen the panes. */
  await openSettings(page, !isMobile);
  const sheet = settingsSheet(page);

  const { width, height } = await rectangleOf(
    sheet.locator("#notify input.switch").first(),
  );
  expect({ width, height }, "a switch").toEqual(
    isMobile ? { width: 51, height: 31 } : { width: 38, height: 22 },
  );
  const choice = await rectangleOf(
    sheet.locator("#appearance .choice-track > label").first(),
  );
  expect(choice.height, "a choice").toBe(isMobile ? 44 : 28);
});
