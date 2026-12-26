import { rowOf } from "./decisions-view";
import { expect, test } from "./support/test";

/* The header has the switch only where a mouse's window is too narrow for both views side by
   side. A phone has its own in the bar above the page. */
test.use({ viewport: { width: 1024, height: 768 } });
test.skip(({ isMobile }) => isMobile, "the switch in the header is a desk's");

test("the header switches between the Decisions and the Control view, and counts what waits", async ({
  page,
  sessions,
}) => {
  const { sid } = await sessions.add({
    items: {
      "shelf-labels": {
        kind: "action",
        title: "Label the shelves",
        why: "The new labels are printed.",
      },
      "loan-period": { kind: "decision", title: "How long is a loan?" },
    },
  });
  await page.goto(`/#${sid}`);
  await expect(page.locator(".wrap")).toHaveAttribute(
    "data-arrangement",
    "narrow",
  );

  const views = page.locator("#session").getByRole("group", { name: "View" });
  const decisions = views.getByRole("button", { name: /^Decisions/ });
  const control = views.getByRole("button", { name: "Control", exact: true });
  const lists = rowOf(page, "loan-period");
  const message = page.locator("#message-box");

  await expect(decisions).toHaveAttribute("aria-pressed", "true");
  await expect(control).toHaveAttribute("aria-pressed", "false");
  await expect(decisions.getByLabel("2 need you")).toHaveText("2");
  await expect(lists).toBeVisible();
  await expect(message).toBeHidden();

  await control.click();
  await expect(control).toHaveAttribute("aria-pressed", "true");
  await expect(decisions).toHaveAttribute("aria-pressed", "false");
  await expect(decisions.getByLabel("2 need you")).toHaveText("2");
  await expect(message).toBeVisible();
  await expect(lists).toBeHidden();

  await decisions.click();
  await expect(decisions).toHaveAttribute("aria-pressed", "true");
  await expect(control).toHaveAttribute("aria-pressed", "false");
  await expect(lists).toBeVisible();
  await expect(message).toBeHidden();
});
