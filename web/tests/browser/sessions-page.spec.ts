import { listsScroller, rowOf, scrollRowTo, shelves } from "./decisions-view";
import { rectangleOf, scrollOf } from "./support/geometry";
import { expect, test } from "./support/test";

test.skip(({ isMobile }) => !isMobile, "the desk has the list at the side");

test("the title of the phone's bar opens the sessions page and leads back", async ({
  page,
  sessions,
}) => {
  const [first, second] = await sessions.addAll([
    { items: shelves() },
    { items: { "loan-period": { kind: "decision", title: "How long?" } } },
  ]);
  await page.goto(`/#${first.sid}`);
  const title = page.locator("#sessions-switch");
  const list = page.locator("#tabs");
  const workspace = page.locator(".workspace");
  const scroller = listsScroller(page, "phone");
  await expect(title).toContainText(first.title);
  await expect(list).toBeHidden();
  await scrollRowTo(scroller, rowOf(page, "shelf-10"), 250);
  const { top: place } = await scrollOf(scroller);

  await title.click();

  await expect(list).toBeVisible();
  await expect(title).toHaveAttribute("aria-expanded", "true");
  await expect(workspace).toHaveJSProperty("inert", true);
  await expect(page.locator(`#tab-${first.sid}`)).toBeFocused();
  await expect(page.locator(`#tab-${first.sid}`)).toHaveAttribute(
    "aria-current",
    "true",
  );
  await expect(page.locator("#start-open")).toBeVisible();
  const { top, left, right } = await rectangleOf(list);
  expect(top).toBeCloseTo(
    (await rectangleOf(page.locator("#phone-bar"))).bottom,
    0,
  );
  expect(right - left).toBeCloseTo(page.viewportSize()!.width, 0);

  await title.click();

  await expect(list).toBeHidden();
  await expect(title).toHaveAttribute("aria-expanded", "false");
  await expect(title).toBeFocused();
  await expect(workspace).toHaveJSProperty("inert", false);
  expect((await scrollOf(scroller)).top, "the page keeps its place").toBe(
    place,
  );

  await title.click();
  await page.keyboard.press("Escape");
  await expect(list).toBeHidden();
  await expect(title).toBeFocused();

  await title.click();
  await page.locator(`#tab-${second.sid}`).click();
  await expect(list).toBeHidden();
  await expect(title).toContainText(second.title);
  await expect(title).toBeFocused();
  await expect(rowOf(page, "loan-period")).toBeVisible();
});

test("a session's row tapped by touch takes no hover colour", async ({
  page,
  sessions,
}) => {
  const [shown, tapped, untouched] = await sessions.addAll([{}, {}, {}]);
  /* Without the fade, a colour is the row's final one as soon as it is read. */
  await page.emulateMedia({ reducedMotion: "reduce" });
  await page.goto(`/#${shown.sid}`);
  await page.locator("#sessions-switch").tap();
  /* The click would choose the session and close the list. Held back, the tapped row stays on
     screen, in the same state as the untouched one. */
  await page
    .locator("#tabs")
    .evaluate((list) =>
      list.addEventListener("click", (event) => event.stopPropagation(), true),
    );
  const row = page.locator(`#tab-${tapped.sid}`);
  const resting = await page
    .locator(`#tab-${untouched.sid}`)
    .evaluate((element) => getComputedStyle(element).backgroundColor);

  await row.tap();

  await expect
    .poll(() => row.evaluate((element) => element.matches(":hover")))
    .toBe(true);
  await expect(row).toHaveCSS("background-color", resting);
});
