import { openPlace, placeButton } from "./navigation";
import { rowOf, scrollRowTo, shelves } from "./overview";
import { rectangleOf } from "./support/geometry";
import { expect, test } from "./support/test";

/* A mouse's window too narrow for both views side by side, as a phone's always is. */
test.use({
  viewport: async ({ isMobile, viewport }, use) => {
    await use(isMobile ? viewport : { width: 1024, height: 768 });
  },
});

test("a narrow window's header switches between the items and Control, and counts what waits", async ({
  page,
  sessions,
  isMobile,
}) => {
  test.skip(isMobile, "a phone has its places at the bottom of the window");
  const { sid } = await sessions.add({
    items: {
      "shelf-labels": {
        kind: "action",
        title: "Label the shelves",
        why: "The new labels are printed.",
      },
      "loan-period": { kind: "decision", title: "How long is a loan?" },
      "shelf-count": {
        kind: "report",
        title: "The shelves are counted",
        body: "Nothing is missing.",
      },
    },
  });
  await page.goto(`/#${sid}`);
  await expect(page.locator(".wrap")).toHaveAttribute(
    "data-arrangement",
    "narrow",
  );

  const places = page
    .locator("#session")
    .getByRole("group", { name: "Places of the session" });
  const items = places.getByRole("button", { name: /^Items/ });
  const control = places.getByRole("button", { name: "Control", exact: true });
  const lists = rowOf(page, "loan-period");
  const message = page.locator("#message-box");

  await expect(items).toHaveAttribute("aria-current", "true");
  await expect(control).not.toHaveAttribute("aria-current", "true");
  const counted = items.getByLabel("3 in all: 2 need you, 1 to read");
  await expect(counted).toHaveText("3");
  await expect(counted).toHaveAttribute("title", "Needs you · 1 to read");
  await expect(lists).toBeVisible();
  await expect(message).toBeHidden();

  await control.click();
  await expect(control).toHaveAttribute("aria-current", "true");
  await expect(items).not.toHaveAttribute("aria-current", "true");
  await expect(counted).toHaveText("3");
  await expect(message).toBeVisible();
  await expect(lists).toBeHidden();

  await items.click();
  await expect(items).toHaveAttribute("aria-current", "true");
  await expect(control).not.toHaveAttribute("aria-current", "true");
  await expect(lists).toBeVisible();
  await expect(message).toBeHidden();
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
});

test("the row being read stands where it stood after a visit to the Control view, which leaves no focus in the lists", async ({
  page,
  sessions,
  isMobile,
}) => {
  const { sid } = await sessions.add({ items: shelves() });
  await page.goto(`/#${sid}`);
  const read = rowOf(page, "shelf-10");
  /* The other project's window is one whose document scrolls. */
  await scrollRowTo(page.locator(isMobile ? "#page-pane" : "html"), read, 250);
  await read.focus();
  const { top } = await rectangleOf(read);

  /* The header has scrolled away with its switch, so a desk goes by the address. */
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
