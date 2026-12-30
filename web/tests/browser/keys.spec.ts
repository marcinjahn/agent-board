import { expectPlaceChosen } from "./navigation";
import { expect, test } from "./support/test";

test("?, n and the places' numbers open what they name", async ({
  page,
  isMobile,
  sessions,
  terminal,
}) => {
  test.skip(isMobile, "the keys are a desk's");
  const { sid } = await sessions.add({
    initiative: {
      name: "catalogue-migration",
      phases: [{ title: "Export the records", status: "in_progress" }],
    },
  });
  await page.goto(`/#${sid}`);
  await terminal.connected();

  await page.keyboard.press("?");
  await expect(page.locator("#shortcuts")).toBeVisible();
  const hints = page.locator("#key-list > span");
  await expect(hints.nth(0)).toHaveText("1 Overview");
  await expect(hints.nth(1)).toHaveText("2 Initiative");
  await expect(hints.nth(2)).toHaveText("3 Control");
  const beyondTheList = await page.locator("#key-list").evaluate((list) => {
    const { right } = list.getBoundingClientRect();
    return [...list.children]
      .filter((hint) => hint.getBoundingClientRect().right > right + 0.5)
      .map((hint) => hint.textContent);
  });
  expect(beyondTheList).toEqual([]);
  await page.keyboard.press("Escape");
  await expect(page.locator("#shortcuts")).toBeHidden();

  await page.keyboard.press("n");
  await expect(page.locator("#start-panel")).toBeVisible();
  /* The form has the focus, and a number typed into it would name no place. */
  await page.keyboard.press("Escape");
  await expect(page.locator("#start-panel")).toBeHidden();

  await page.keyboard.press("2");
  await expectPlaceChosen(page, "initiative");
  await expect(page).toHaveURL(new RegExp(`#${sid}/initiative$`));
  await page.keyboard.press("1");
  await expectPlaceChosen(page, "items");
  await expect(page).toHaveURL(new RegExp(`#${sid}$`));
  await page.keyboard.press("3");
  await expect
    .poll(() =>
      page.evaluate(() => !!document.activeElement?.closest("#terminal-frame")),
    )
    .toBe(true);
});
