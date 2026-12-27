import { hold, rowOf } from "./decisions-view";
import { expect, test } from "./support/test";

test.skip(
  ({ isMobile }) => !isMobile,
  "the view switch in the bar is a phone's",
);

test("every press is drawn while the server does not answer", async ({
  page,
  sessions,
}) => {
  const { sid } = await sessions.add({
    items: {
      "loan-period": {
        kind: "decision",
        title: "How long is a loan?",
        order: 1,
      },
      "shelf-codes": {
        kind: "action",
        title: "Apply the codes",
        why: "The new labels are printed.",
        order: 2,
      },
    },
    initiative: {
      name: "catalogue-migration",
      phases: [
        {
          title: "Member records",
          status: "completed",
          startedAt: "2026-03-02T08:00:00Z",
          completedAt: "2026-03-02T12:00:00Z",
        },
        {
          title: "Card index",
          status: "in_progress",
          startedAt: "2026-03-03T08:00:00Z",
        },
      ],
    },
  });
  await page.goto(`/#${sid}`);
  const itemsHead = page
    .locator("#main-items")
    .getByRole("button", { name: /^Items/ });
  await expect(itemsHead.locator(".count")).toHaveText("2");
  await expect(page).toHaveTitle("(2) agent-board");

  /* The page asks for the plan when its section is first unfolded, and keeps it. */
  const initiative = page.locator('[data-view="initiative"]');
  const fold = initiative.locator(".view-fold");
  const group = initiative.getByRole("button", { name: /^Completed phases/ });
  await fold.click();
  await expect(group).toBeVisible();
  await fold.click();
  await expect(group).toBeHidden();

  const letAnswer = await hold(page, /\/api\//);

  await test.step("Close", async () => {
    await rowOf(page, "loan-period")
      .getByRole("button", { name: "Close without answering" })
      .click();
    await expect(
      page.locator('#main-items .list.queue [data-item="loan-period"]'),
    ).toHaveCount(0);
    await expect(itemsHead.locator(".count")).toHaveText("1");
    await expect(page.locator("#bar-lead .count")).toHaveText("1");
    await expect(page).toHaveTitle("(1) agent-board");
  });

  await test.step("an item's fold", async () => {
    const row = rowOf(page, "shelf-codes");
    const fold = row.getByRole("button", {
      name: "Details of Apply the codes",
    });
    await expect(row.locator(".row-detail")).toBeVisible();
    await fold.click();
    await expect(fold).toHaveAttribute("aria-expanded", "false");
    await expect(row.locator(".row-detail")).toBeHidden();
  });

  await test.step("a section", async () => {
    await expect(initiative.locator(".view-body")).toBeHidden();
    await fold.click();
    await expect(fold).toHaveAttribute("aria-expanded", "true");
    await expect(initiative.locator(".view-body")).toBeVisible();
  });

  await test.step("a group", async () => {
    await expect(group).toHaveAttribute("aria-expanded", "false");
    await group.click();
    await expect(group).toHaveAttribute("aria-expanded", "true");
    await expect(initiative.getByText("Member records")).toBeVisible();
  });

  await test.step("the view switch", async () => {
    const control = page
      .locator("#bar-views")
      .getByRole("button", { name: "Control" });
    await control.click();
    await expect(control).toHaveAttribute("aria-pressed", "true");
    await expect(rowOf(page, "shelf-codes")).toBeHidden();
  });

  const saved = page.waitForResponse(/\/user$/);
  letAnswer();
  await saved;
});
