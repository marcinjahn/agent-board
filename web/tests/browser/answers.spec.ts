import type { Page } from "@playwright/test";

import { boardRead, holdSaves, poll, rowOf } from "./overview";
import { expect, test } from "./support/test";

const LOAN_PERIOD = {
  kind: "decision",
  title: "How long may a member keep a borrowed book?",
  options: [{ label: "Three weeks" }, { label: "Four weeks" }],
  order: 1,
};

/** Has the server's board say how far the delivery of an item's answer got. */
async function scriptDelivery(page: Page, item: string) {
  let state: string | null = null;
  await page.route(/\/api\/board(\?|$)/, async (route) => {
    const response = await route.fetch();
    const board = await response.json();
    for (const session of board.sessions)
      for (const entry of session.items ?? [])
        if (state !== null && entry.id === item)
          Object.assign(
            entry,
            { typed: state },
            /* The session's prompt that confirms an answer closes its item. */
            state === "delivered" && { status: "done", pending: false },
          );
    await route.fulfill({ response, json: board });
  });
  return (next: string) => (state = next);
}

test(
  "a chosen option is saved, and its row says how far its delivery got",
  { tag: "@any-size" },
  async ({ page, board, sessions }) => {
    const { sid, title } = await sessions.add({
      items: { "loan-period": LOAN_PERIOD },
    });
    await page.clock.install();
    const delivery = await scriptDelivery(page, "loan-period");
    await page.goto(`/#${sid}`);
    const row = rowOf(page, "loan-period");
    const again = row.getByRole("button", { name: /send again/i });
    delivery("sending");

    const letSave = await holdSaves(page);
    const posted = page.waitForRequest(
      (request) => request.method() === "POST" && /\/user$/.test(request.url()),
    );
    await row.getByRole("button", { name: "Four weeks" }).click();
    expect((await posted).postDataJSON()).toEqual({ answer: "Four weeks" });

    await expect(row).toContainText("Your answer: Four weeks");
    await expect(row).toContainText("Saved. Sending.");
    await expect(again).toHaveCount(0);
    await expect(page).toHaveTitle(`${title} - agent-board`);
    await letSave();
    const stored = await board.request(`api/sessions/${sid}`);
    expect(JSON.stringify(stored)).toContain('"answer":"Four weeks"');

    delivery("unconfirmed");
    await poll(page);
    await expect(row).toContainText("Saved. Sent, not confirmed.");
    await expect(again).toBeVisible();

    delivery("failed");
    await poll(page);
    await expect(row).toContainText("Saved. Could not deliver.");
    const repeated = page.waitForRequest(
      (request) => request.method() === "POST" && /\/user$/.test(request.url()),
    );
    await again.click();
    expect((await repeated).postDataJSON()).toEqual({ sendAgain: true });

    delivery("delivered");
    await poll(page);
    await page.locator("#done-toggle").click();
    await expect(row).toContainText("Decided: Four weeks");
    await expect(row).toContainText("Delivered.");
    await expect(again).toHaveCount(0);
  },
);

test(
  "an answer in the user's own words is saved, and is decided once the session closes it",
  { tag: "@any-size" },
  async ({ page, board, sessions }) => {
    const { sid } = await sessions.add({
      items: { "loan-period": LOAN_PERIOD },
    });
    await page.clock.install();
    await page.goto(`/#${sid}`);
    const row = rowOf(page, "loan-period");

    const answer = row.getByRole("textbox", { name: "Your answer" });
    const letSave = await holdSaves(page);
    await answer.fill("Five weeks");
    await row.getByRole("button", { name: "Save answer" }).click();

    await expect(row).toContainText("Your answer: Five weeks");
    await expect(row).toContainText("Saved. Sending.");
    await expect(answer).toHaveCount(0);
    await letSave();
    await board.cli(
      "item",
      "--session",
      sid,
      "loan-period",
      JSON.stringify({ status: "done" }),
    );
    await poll(page);
    await page.locator("#done-toggle").click();
    await expect(row).toContainText("Decided: Five weeks");
  },
);

test(
  "a typed answer stays through polls until it is saved",
  { tag: "@any-size" },
  async ({ page, board, sessions }) => {
    const { sid } = await sessions.add({
      items: { "loan-period": LOAN_PERIOD },
    });
    await page.clock.install();
    await page.goto(`/#${sid}`);
    const row = rowOf(page, "loan-period");
    const answer = row.getByRole("textbox", { name: "Your answer" });
    await answer.fill("Five weeks, six in summer");

    await board.cli(
      "item",
      "--session",
      sid,
      "loan-period",
      JSON.stringify({ title: "How long is a loan?" }),
    );
    const answered = page.waitForResponse(/\/api\/board(\?|$)/);
    await poll(page);
    await answered;
    await expect(answer).toBeFocused();
    await expect(answer).toHaveValue("Five weeks, six in summer");
    await answer.blur();
    await expect(row, "the held back change is drawn").toContainText(
      "How long is a loan?",
    );
    await expect(answer).toHaveValue("Five weeks, six in summer");

    let refuse!: () => void;
    const refused = new Promise<void>((resolve) => (refuse = resolve));
    await page.route(/\/user$/, async (route) => {
      await refused;
      await route.fulfill({ status: 500, json: { error: "out of order" } });
    });
    await row.getByRole("button", { name: "Save answer" }).click();
    await expect(row).toContainText("Your answer: Five weeks, six in summer");
    await expect(answer).toHaveCount(0);

    refuse();
    await expect(page.locator("#note")).toHaveText(
      "That change was not saved. Try again.",
    );
    await expect(row.locator(".unsaved").first()).toBeVisible();
    await expect(row).toContainText("That change was not saved. Try again.");
    await expect(answer).toHaveValue("Five weeks, six in summer");

    await page.unroute(/\/user$/);
    /* The page asks for the board once the answer is saved, and only then lets go of the draft. */
    const reread = boardRead(page);
    await row.getByRole("button", { name: "Save answer" }).click();
    await expect(row).toContainText("Your answer: Five weeks, six in summer");
    await expect(answer).toHaveCount(0);
    await reread;

    await row.getByRole("button", { name: "Change" }).click();
    await expect(answer, "the draft went with its answer").toHaveValue("");
  },
);
