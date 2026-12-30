import { openPlace } from "./navigation";
import { itemRows, openedSheet, rowOf, sessionName } from "./overview";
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

const PLAN = {
  name: "catalogue-migration",
  phases: [
    {
      title: "Card index",
      status: "in_progress",
      tasks: [{ id: 1, title: "Scan", status: "pending" }],
    },
    {
      title: "Loan history",
      status: "pending",
      tasks: [{ id: 1, title: "Import", status: "pending" }],
    },
  ],
};

test(
  "the search shows the items that hold every word, also closed ones, and says that none does",
  { tag: "@any-size" },
  async ({ page, sessions }) => {
    const { sid } = await sessions.add({
      items: {
        ...ITEMS,
        "night-run": {
          kind: "report",
          title: "The night run",
          body: "No periodical was overdue.",
          status: "done",
        },
      },
    });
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
    const open = [
      "loan-period",
      "shelf-codes",
      "opening-hours",
      "barcode-supplier",
    ];
    await found(...open);

    await search.fill("confirm");
    await found("opening-hours", "fine-table");
    await search.fill("FRIDAY poster");
    await found("opening-hours");
    await search.fill("codes.csv");
    await found("shelf-codes");
    await search.fill("night run");
    await found("night-run");
    await search.fill("periodical");
    await found();
    await expect(page.locator("#main-items")).toContainText(
      "No items match “periodical”. The texts of read reports are not searched.",
    );

    await search.press("Escape");
    await expect(search).toHaveValue("");
    await expect(search).not.toBeFocused();
    await found(...open);
    await expect(page.locator("#finished-toggle")).toHaveAttribute(
      "aria-expanded",
      "false",
    );
  },
);

test("the keys move one cursor through the rows of both places, into the search and into a sheet and back", async ({
  page,
  sessions,
}, { project }) => {
  const [{ sid }, other] = await sessions.addAll([
    { items: ITEMS, initiative: PLAN },
    {},
  ]);
  await page.goto(`/#${sid}`);
  const row = (id: string) => rowOf(page, id);
  const search = page.locator("#q");
  const sheet = openedSheet(page);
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

  /* Space goes to the first answer of a decision. */
  await page.keyboard.press("Space");
  await expect(
    sheet.getByRole("button", { name: "Three weeks" }),
  ).toBeFocused();
  await page.keyboard.press("Escape");
  await expect(sheet).toBeHidden();
  await hasCursor("loan-period");
  await page.keyboard.press("Enter");
  await expect(sheet).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(sheet).toBeHidden();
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

  /* Space on an action ticks it, with no sheet on the way. */
  await page.keyboard.press("k");
  await hasCursor("shelf-codes");
  await page.keyboard.press("Space");
  await expect(row("shelf-codes")).toHaveCount(0);
  await expect(sheet).toBeHidden();

  await openPlace(page, "initiative");
  const step = (path: string) => page.locator(`[data-step$="${path}"]`);
  await expect(step("/phase/1")).toBeVisible();
  await page.keyboard.press("/");
  await expect(search).toBeHidden();
  await page.keyboard.press("j");
  await expect(step("/phase/1")).toBeFocused();
  await page.keyboard.press("j");
  await expect(step("/phase/1/task/1")).toBeFocused();
  await page.keyboard.press("j");
  await expect(step("/phase/2")).toBeFocused();
  await page.keyboard.press("Space");
  await expect(step("/phase/2/task/1")).toBeVisible();
  await expect(sheet).toBeHidden();
  await page.keyboard.press("Enter");
  await expect(sheet).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(sheet).toBeHidden();
  await expect(step("/phase/2")).toBeFocused();

  await openPlace(page, "items");
  await page.keyboard.press("l");
  await expect(sessionName(page, project.name)).toContainText(other.title);
  await page.keyboard.press("h");
  await expect(row("loan-period")).toBeVisible();
});

test(
  "the finished end shows its newest rows and the rest when asked, and a search leaves it as it was",
  { tag: "@any-size" },
  async ({ page, sessions }) => {
    const finished = Object.fromEntries(
      Array.from({ length: 7 }, (_, index) => [
        `returned-${index + 1}`,
        {
          kind: "action",
          title: `Confirm return ${index + 1}`,
          status: "done",
        },
      ]),
    );
    const { sid } = await sessions.add({
      items: { "loan-period": ITEMS["loan-period"], ...finished },
    });
    await page.goto(`/#${sid}`);
    const search = page.getByRole("searchbox", { name: "Search items" });
    const header = page.locator("#finished-toggle");
    const rows = page.locator("#items-finished [data-item]");
    await expect(rows).toHaveCount(0);
    await header.click();
    await expect(rows).toHaveCount(5);
    await page.getByRole("button", { name: "Show 2 more" }).click();
    await expect(rows).toHaveCount(7);
    /* The first of the two that were asked for, whichever items the server's times put there. */
    await expect(rows.nth(5)).toBeFocused();
    await search.fill("confirm");
    await expect(rowOf(page, "loan-period")).toHaveCount(0);
    await header.click();
    await expect(rows).toHaveCount(7);
    await search.press("Escape");
    await expect(rowOf(page, "loan-period")).toBeVisible();
    await expect(rows, "the press is not remembered").toHaveCount(7);

    await header.click();
    await expect(rows).toHaveCount(0);
    await search.fill("return 7");
    await expect(rows).toHaveCount(1);
    await search.press("Escape");
    await expect(header).toHaveAttribute("aria-expanded", "false");
  },
);

test("with everything finished the search stands ready, and the finished end is open only while it holds words", async ({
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
  await expect(page.locator("#finished-toggle")).toBeVisible();
  await expect(search).toBeVisible();
  await expect(rowOf(page, "fine-table")).toHaveCount(0);
  await expect(rowOf(page, "fines-pr")).toHaveCount(0);

  await page.keyboard.press("/");
  await expect(search).toBeFocused();
  await page.keyboard.type("fine");
  await expect(rowOf(page, "fine-table")).toBeVisible();
  await expect(rowOf(page, "fines-pr")).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(search).toHaveValue("");
  await expect(search).not.toBeFocused();
  await expect(rowOf(page, "fine-table")).toHaveCount(0);
  await expect(rowOf(page, "fines-pr")).toHaveCount(0);
});
