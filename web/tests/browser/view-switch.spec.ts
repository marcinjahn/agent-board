import { openPlace, placeButton } from "./navigation";
import { openedSheet, rowOf, scrollRowTo, shelves } from "./overview";
import { rectangleOf } from "./support/geometry";
import { expect, test } from "./support/test";

/* A mouse's window too narrow for panes, so it shows one place at a time, as a phone does. */
test.use({
  viewport: async ({ isMobile, viewport }, use) => {
    await use(isMobile ? viewport : { width: 880, height: 700 });
  },
});

test("a desk's switch shows the initiative beside the terminal, and an address opens its place", async ({
  page,
  sessions,
  isMobile,
}) => {
  test.skip(isMobile, "only a desk has the switch beside the terminal");
  await page.setViewportSize({ width: 1400, height: 900 });
  const { sid } = await sessions.add({
    items: shelves(),
    initiative: {
      name: "catalogue-migration",
      phases: [{ title: "Export the records", status: "in_progress" }],
    },
  });
  const items = page.locator("#main-items");
  const initiative = page.locator('#main-initiative [data-view="initiative"]');
  const control = page.locator("#control");
  const expectPlace = async (place: "items" | "initiative") => {
    await expect(placeButton(page, place)).toHaveAttribute(
      "aria-current",
      "true",
    );
    await expect(items).toBeVisible({ visible: place === "items" });
    await expect(initiative).toBeVisible({ visible: place === "initiative" });
    await expect(control).toBeVisible();
  };

  await page.goto(`/#${sid}`);
  await expect(page.locator(".wrap")).toHaveAttribute("data-view", "both");
  await expectPlace("items");
  await openPlace(page, "initiative");
  await expect(page).toHaveURL(new RegExp(`#${sid}/initiative$`));
  await expectPlace("initiative");
  await openPlace(page, "items");
  await expect(page).toHaveURL(new RegExp(`#${sid}$`));
  await expectPlace("items");

  const open = async (address: string) => {
    await page.goto("about:blank");
    await page.goto(address);
  };
  await open(`/#${sid}/control`);
  await expectPlace("items");
  await expect(page.locator("#message-box")).toBeVisible();
  await open(`/#${sid}/item/shelf-10`);
  await expectPlace("items");
  await expect(rowOf(page, "shelf-10")).toHaveAttribute("data-landed", "");
  await expect(openedSheet(page)).toContainText("Label shelf 10");
});

test("the row being read stands where it stood after a visit to the Control view, which leaves no focus in the lists", async ({
  page,
  sessions,
  isMobile,
}) => {
  const { sid } = await sessions.add({ items: shelves() });
  await page.goto(`/#${sid}`);
  const read = rowOf(page, "shelf-10");
  await scrollRowTo(page.locator("#page-pane"), read, 250);
  await read.focus();
  const { top } = await rectangleOf(read);

  /* A click on the bar would take the focus itself, so a mouse's window goes by the address. */
  const show = async (place: "items" | "control") => {
    if (isMobile) await openPlace(page, place);
    else
      await page.evaluate(
        (address) => {
          location.hash = address;
        },
        place === "control" ? `${sid}/control` : sid,
      );
  };
  const focusInLists = () =>
    page
      .locator("#main-items")
      .evaluate((lists) => lists.contains(document.activeElement));
  expect(await focusInLists()).toBe(true);

  await show("control");
  await expect(page.locator("#message-box")).toBeVisible();
  await expect(read).toBeHidden();
  await expect.poll(focusInLists).toBe(false);

  await show("items");
  await expect(read).toBeVisible();
  await expect
    .poll(async () => Math.abs((await rectangleOf(read)).top - top), {
      message: "how far the row is from its place",
    })
    .toBeLessThanOrEqual(1);
});
