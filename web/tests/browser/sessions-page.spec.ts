import { backButton, backToList } from "./navigation";
import { listsScroller, rowOf, scrollRowTo, shelves } from "./overview";
import { rectangleOf } from "./support/geometry";
import { expect, test } from "./support/test";

test.skip(({ isMobile }) => !isMobile, "the desk has the list at the side");

test("a phone's sessions list is a page of its own, one level above a session", async ({
  page,
  sessions,
}) => {
  const [first, second, untouched] = await sessions.addAll([
    { items: shelves() },
    { items: { "loan-period": { kind: "decision", title: "How long?" } } },
    {},
  ]);
  /* Without the fade, a colour is the row's final one as soon as it is read. */
  await page.emulateMedia({ reducedMotion: "reduce" });
  await page.goto(`/#${first.sid}`);
  const name = page.locator("#bar-name");
  const list = page.locator("#tabs");
  const tab = page.locator(`#tab-${first.sid}`);
  await expect(name).toHaveText(first.title);
  await expect(list).toBeHidden();
  await scrollRowTo(listsScroller(page, "phone"), rowOf(page, "shelf-10"), 250);

  await backToList(page);

  await expect(list).toBeVisible();
  await expect(rowOf(page, "shelf-10")).toBeHidden();
  await expect(tab).toBeFocused();
  await expect(tab).toHaveAttribute("aria-current", "true");
  await expect(page.locator(".list-foot #start-open")).toBeVisible();
  const { top, left, right } = await rectangleOf(page.locator("#page-pane"));
  expect(top).toBeCloseTo(
    (await rectangleOf(page.locator("#phone-bar"))).bottom,
    0,
  );
  expect(right - left).toBeCloseTo(page.viewportSize()!.width, 0);

  await tab.click();
  await expect(list).toBeHidden();
  await expect(name).toHaveText(first.title);
  await expect(backButton(page)).toBeFocused();

  await backToList(page);
  await page.locator(`#tab-${second.sid}`).click();
  await expect(list).toBeHidden();
  await expect(name).toHaveText(second.title);
  await expect(backButton(page)).toBeFocused();
  await expect(rowOf(page, "loan-period")).toBeVisible();

  await test.step("a session's row tapped by touch takes no hover colour", async () => {
    await backToList(page);
    /* The click would choose the session and leave the list. Held back, the tapped row stays on
       screen, in the same state as the untouched one. */
    await list.evaluate((element) =>
      element.addEventListener(
        "click",
        (event) => event.stopPropagation(),
        true,
      ),
    );
    const resting = await page
      .locator(`#tab-${untouched.sid}`)
      .evaluate((element) => getComputedStyle(element).backgroundColor);

    await tab.tap();

    await expect
      .poll(() => tab.evaluate((element) => element.matches(":hover")))
      .toBe(true);
    await expect(tab).toHaveCSS("background-color", resting);
  });
});

test("an empty board's sessions list says so, with New session under it", async ({
  page,
}) => {
  await page.goto("/");

  await expect(page.locator(".bar-heading")).toHaveText("Sessions");
  await expect(
    page.getByRole("heading", { name: "No sessions on this board yet" }),
  ).toBeVisible();
  await expect(page.locator(".list-foot #start-open")).toBeVisible();
});
