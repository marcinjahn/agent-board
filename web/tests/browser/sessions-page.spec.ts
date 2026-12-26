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
  expect((await scrollOf(scroller)).top, "the page keeps its place").toBe(place);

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
