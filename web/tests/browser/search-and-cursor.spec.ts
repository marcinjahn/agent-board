import { itemRows, rowOf } from "./decisions-view";
import { expect, test } from "./support/test";

const ITEMS = {
  "loan-period": {
    kind: "decision",
    title: "How long may a member keep a borrowed book?",
    options: [{ label: "Three weeks" }, { label: "Four weeks" }],
    order: 1,
  },
  "shelf-codes": {
    kind: "action",
    title: "Apply the new shelf codes",
    commands: [{ text: "catalogue import codes.csv" }],
    order: 2,
  },
  "opening-hours": {
    kind: "action",
    title: "Confirm the opening hours",
    why: "The poster for the entrance goes to print on Friday.",
    order: 3,
  },
  "barcode-supplier": {
    kind: "waiting",
    title: "The supplier's barcode labels",
    order: 4,
  },
  "fine-table": {
    kind: "action",
    title: "Confirm the fine table",
    status: "done",
    order: 5,
  },
};

test(
  "the search shows the items that hold every word, also closed ones",
  { tag: "@any-size" },
  async ({ page, sessions }) => {
    const { sid } = await sessions.add({ items: ITEMS });
    await page.goto(`/#${sid}`);
    const search = page.getByRole("searchbox", { name: "Search items" });
    const rows = itemRows(page).filter({ visible: true });
    const found = (...ids: string[]) =>
      expect
        .poll(() =>
          rows.evaluateAll((all) =>
            all.map((row) => row.getAttribute("data-item")),
          ),
        )
        .toEqual(ids);
    await found(
      "loan-period",
      "shelf-codes",
      "opening-hours",
      "barcode-supplier",
    );

    await search.fill("confirm");
    await found("opening-hours", "fine-table");
    await expect(
      rowOf(page, "opening-hours").locator(".ord"),
      "a found row keeps its number",
    ).toHaveText("3");

    await search.fill("FRIDAY poster");
    await found("opening-hours");
    await search.fill("codes.csv");
    await found("shelf-codes");
    await search.fill("periodical");
    await found();
    await expect(page.locator("#main-items")).toContainText(
      "No items match “periodical”.",
    );

    await search.press("Escape");
    await expect(search).toHaveValue("");
    await expect(search).not.toBeFocused();
    await found(
      "loan-period",
      "shelf-codes",
      "opening-hours",
      "barcode-supplier",
    );
  },
);

test("the keys move one cursor through the rows and into the search and back", async ({
  page,
  sessions,
}) => {
  const [{ sid }, other] = await sessions.addAll([{ items: ITEMS }, {}]);
  await page.goto(`/#${sid}`);
  const row = (id: string) => rowOf(page, id);
  const search = page.locator("#q");
  await expect(row("loan-period")).toBeVisible();
  const hasCursor = async (id: string) => {
    await expect(row(id)).toBeFocused();
    await expect(
      itemRows(page).and(page.locator('[tabindex="0"]')),
      "one row is reached with Tab",
    ).toHaveCount(1);
    await expect(row(id)).toHaveAttribute("tabindex", "0");
  };

  await page.keyboard.press("j");
  await hasCursor("loan-period");
  await page.keyboard.press("ArrowDown");
  await hasCursor("shelf-codes");
  await page.keyboard.press("j");
  await hasCursor("opening-hours");
  await page.keyboard.press("k");
  await hasCursor("shelf-codes");
  await page.keyboard.press("ArrowUp");
  await hasCursor("loan-period");

  await page.keyboard.press("Space");
  const choice = row("loan-period").getByRole("button", {
    name: "Three weeks",
  });
  await expect(choice).toBeFocused();
  await page.keyboard.press("Escape");
  await hasCursor("loan-period");

  await page.keyboard.press("/");
  await expect(search).toBeFocused();
  await page.keyboard.type("confirm");
  await expect(row("loan-period")).toHaveCount(0);
  await page.keyboard.press("Enter");
  await hasCursor("opening-hours");
  await page.keyboard.press("Escape");
  await expect(search).toHaveValue("");
  await expect(row("loan-period")).toBeVisible();
  await hasCursor("opening-hours");

  await page.keyboard.press("l");
  await expect(page.locator("#session h1")).toContainText(other.title);
  await page.keyboard.press("h");
  await expect(row("loan-period")).toBeVisible();
});

test(
  "what is finished stands below the views, and folding the items hides none of it",
  { tag: "@any-size" },
  async ({ page, sessions }) => {
    const { sid } = await sessions.add({
      items: ITEMS,
      deployments: [
        { number: 12, title: "Print shelf labels", state: "queued" },
      ],
    });
    await page.goto(`/#${sid}`);
    const lists = page.locator("#main-items");
    await expect(
      lists.locator(".view-name"),
      "one order from top to bottom",
    ).toHaveText(["Items", "Deployments", "Finished items"]);

    await lists.getByRole("button", { name: /^Items/ }).click();
    await expect(rowOf(page, "loan-period")).toBeHidden();
    await page.locator("#done-toggle").click();
    await expect(rowOf(page, "fine-table")).toBeVisible();
  },
);

test(
  "during a search a press on a finished section's header leaves it open",
  { tag: "@any-size" },
  async ({ page, sessions }) => {
    const { sid } = await sessions.add({ items: ITEMS });
    await page.goto(`/#${sid}`);
    const search = page.getByRole("searchbox", { name: "Search items" });
    const header = page.locator("#done-toggle");
    await header.click();
    await expect(rowOf(page, "fine-table")).toBeVisible();

    await search.fill("confirm");
    await expect(rowOf(page, "loan-period")).toHaveCount(0);
    await header.click();
    await expect(rowOf(page, "fine-table")).toBeVisible();

    await search.press("Escape");
    await expect(rowOf(page, "loan-period")).toBeVisible();
    await expect(
      rowOf(page, "fine-table"),
      "the press is not remembered after the search",
    ).toBeVisible();
  },
);

test("with nothing open the search field comes for its key and leaves after it", async ({
  page,
  sessions,
}) => {
  const { sid } = await sessions.add({
    items: {
      "fine-table": ITEMS["fine-table"],
      "fines-pr": {
        kind: "pr",
        title: "Count the fines per day",
        url: "https://github.com/example-library/lending-library/pull/38",
        status: "done",
      },
    },
  });
  await page.goto(`/#${sid}`);
  const search = page.locator("#q");
  await expect(page.locator("#done-toggle")).toBeVisible();
  await expect(search).toBeHidden();
  await expect(rowOf(page, "fine-table")).toBeHidden();
  await expect(rowOf(page, "fines-pr")).toBeHidden();

  await page.keyboard.press("/");
  await expect(search).toBeFocused();
  await page.keyboard.type("fine");
  await expect(rowOf(page, "fine-table")).toBeVisible();
  await expect(rowOf(page, "fines-pr")).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(search).toBeHidden();
  await expect(
    rowOf(page, "fine-table"),
    "the history closes with the search",
  ).toBeHidden();
  await expect(rowOf(page, "fines-pr")).toBeHidden();
});
