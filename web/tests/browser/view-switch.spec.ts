import { rowOf, scrollRowTo, shelves } from "./overview";
import { rectangleOf } from "./support/geometry";
import { expect, test } from "./support/test";

/* A mouse's window too narrow for both views side by side, as a phone's always is. */
test.use({
  viewport: async ({ isMobile, viewport }, use) => {
    await use(isMobile ? viewport : { width: 1024, height: 768 });
  },
});

test("the header switches between the Overview and the Control view, and counts what waits", async ({
  page,
  sessions,
  isMobile,
}) => {
  test.skip(isMobile, "a phone has the switch in the bar above the page");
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

  const views = page.locator("#session").getByRole("group", { name: "View" });
  const overview = views.getByRole("button", { name: /^Overview/ });
  const control = views.getByRole("button", { name: "Control", exact: true });
  const lists = rowOf(page, "loan-period");
  const message = page.locator("#message-box");

  await expect(overview).toHaveAttribute("aria-pressed", "true");
  await expect(control).toHaveAttribute("aria-pressed", "false");
  const counted = overview.getByLabel("3 in all: 2 need you, 1 to read");
  await expect(counted).toHaveText("3");
  await expect(counted).toHaveAttribute("title", "Needs you · 1 to read");
  await expect(lists).toBeVisible();
  await expect(message).toBeHidden();

  await control.click();
  await expect(control).toHaveAttribute("aria-pressed", "true");
  await expect(overview).toHaveAttribute("aria-pressed", "false");
  await expect(counted).toHaveText("3");
  await expect(message).toBeVisible();
  await expect(lists).toBeHidden();

  await overview.click();
  await expect(overview).toHaveAttribute("aria-pressed", "true");
  await expect(control).toHaveAttribute("aria-pressed", "false");
  await expect(lists).toBeVisible();
  await expect(message).toBeHidden();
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
  const show = async (view: "Overview" | "Control") => {
    if (isMobile)
      await page
        .locator("#bar-views")
        .getByRole("button", { name: view })
        .click();
    else
      await page.evaluate(
        (address) => {
          location.hash = address;
        },
        view === "Control" ? `${sid}/control` : sid,
      );
  };
  const focusInLists = () =>
    page
      .locator("#main-items")
      .evaluate((lists) => lists.contains(document.activeElement));
  expect(await focusInLists()).toBe(true);

  await show("Control");
  await expect(page.locator("#message-box")).toBeVisible();
  await expect(read).toBeHidden();
  await expect.poll(focusInLists).toBe(false);

  await show("Overview");
  await expect(read).toBeVisible();
  await expect
    .poll(async () => Math.abs((await rectangleOf(read)).top - top), {
      message: "how far the row is from its place",
    })
    .toBeLessThanOrEqual(1);
});
