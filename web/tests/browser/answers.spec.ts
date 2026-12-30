import type { Locator, Page } from "@playwright/test";

import { BoardReplies, changeSession } from "./board-replies";
import {
  boardRead,
  closeSheet,
  holdSaves,
  openedSheet,
  openItem,
  poll,
  rowOf,
} from "./overview";
import { rectangleOf, scrollOf } from "./support/geometry";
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

/** Runs `check` in a window of a phone's size, then gives the window its own size back. Both times it
 * waits for the page to be arranged for the new size, which comes later than the size itself. */
async function inPhoneWindow(page: Page, check: () => Promise<void>) {
  const frame = page.locator(".wrap");
  const size = page.viewportSize();
  const arrangement = (await frame.getAttribute("data-arrangement")) ?? "";
  await page.setViewportSize({ width: 375, height: 667 });
  await expect(frame).toHaveAttribute("data-arrangement", "phone");
  await check();
  if (!size) return;
  await page.setViewportSize(size);
  await expect(frame).toHaveAttribute("data-arrangement", arrangement);
}

/** Expects `line` whole in the window and the sheet, between what scrolls there and the buttons. */
async function expectAboveButtons(sheet: Locator, line: Locator) {
  await expect(line).toBeInViewport({ ratio: 1 });
  const said = await rectangleOf(line);
  const box = await rectangleOf(sheet);
  expect(said.left).toBeGreaterThanOrEqual(box.left);
  expect(said.right).toBeLessThanOrEqual(box.right);
  expect(said.top).toBeGreaterThanOrEqual(box.top);
  expect(said.bottom).toBeLessThanOrEqual(box.bottom);
  expect(said.top, "below what scrolls").toBeGreaterThanOrEqual(
    (await rectangleOf(sheet.locator(".pane-body"))).bottom,
  );
  expect(said.bottom, "above the first button").toBeLessThanOrEqual(
    (await rectangleOf(sheet.locator(".pane-foot").getByRole("button").first()))
      .top,
  );
}

/** Expects `field` whole in what scrolls in the sheet, which has to be scrolled for that. */
async function expectScrolledIntoSight(sheet: Locator, field: Locator) {
  const body = sheet.locator(".pane-body");
  expect((await scrollOf(body)).top, "how far it is scrolled").toBeGreaterThan(
    0,
  );
  const inner = await rectangleOf(field);
  const outer = await rectangleOf(body);
  expect(inner.top).toBeGreaterThanOrEqual(outer.top);
  expect(inner.bottom).toBeLessThanOrEqual(outer.bottom);
  expect(inner.bottom, "above the foot").toBeLessThanOrEqual(
    (await rectangleOf(sheet.locator(".pane-foot"))).top,
  );
}

const groupedRow = (page: Page, group: string, item: string) =>
  page.locator(`#${group} [data-item="${item}"]`);

test(
  "a chosen option is saved, and its row and sheet say how far its delivery got",
  { tag: "@any-size" },
  async ({ page, board, sessions }) => {
    const { sid, title } = await sessions.add({
      items: { "loan-period": LOAN_PERIOD },
    });
    await page.clock.install();
    const delivery = await scriptDelivery(page, "loan-period");
    await page.goto(`/#${sid}`);
    const row = rowOf(page, "loan-period");
    const sheet = openedSheet(page);
    const again = sheet.getByRole("button", { name: /send again/i });
    delivery("sending");
    await expect(
      groupedRow(page, "items-needs", "loan-period").locator(".line-part"),
    ).toHaveText(["Decision", "2 answers"]);

    const letSave = await holdSaves(page);
    const posted = page.waitForRequest(
      (request) => request.method() === "POST" && /\/user$/.test(request.url()),
    );
    await openItem(page, "loan-period");
    await sheet.getByRole("button", { name: "Four weeks" }).click();
    expect((await posted).postDataJSON()).toEqual({ answer: "Four weeks" });

    await expect(sheet).toBeHidden();
    await expect(page).toHaveTitle(`${title} - agent-board`);
    await page.locator("#finished-items-toggle").click();
    await expect(
      groupedRow(page, "items-finished-items", "loan-period").locator(
        ".line-part",
      ),
    ).toHaveText(["Decision", "Sending."]);
    const finished = page.locator("#items-finished-items");
    await expect(finished.getByText("Finished items")).toHaveCount(1);
    await expect(
      finished.getByRole("list"),
      "the label of the fold names its only list",
    ).toHaveAccessibleName("Finished items");
    await letSave();
    const stored = await board.request(`api/sessions/${sid}`);
    expect(JSON.stringify(stored)).toContain('"answer":"Four weeks"');

    delivery("unconfirmed");
    await poll(page);
    const troubled = groupedRow(page, "items-waiting", "loan-period");
    await expect(troubled).toContainText("Sent, not confirmed.");
    await openItem(page, "loan-period");
    await expect(sheet).toContainText("Your answer: Four weeks");
    await expect(sheet).toContainText("Saved. Sent, not confirmed.");
    await expect(again).toBeVisible();

    delivery("failed");
    await poll(page);
    await expect(sheet).toContainText("Saved. Could not deliver.");
    await expect(troubled).toContainText("Could not deliver.");
    const repeated = page.waitForRequest(
      (request) => request.method() === "POST" && /\/user$/.test(request.url()),
    );
    await again.click();
    expect((await repeated).postDataJSON()).toEqual({ sendAgain: true });
    await expect(sheet, "sending again is followed in the sheet").toBeVisible();
    await closeSheet(page);

    delivery("delivered");
    await poll(page);
    await expect(row.locator(".line-part")).toHaveText([
      "Decision",
      /^answered/,
      "“Four weeks”",
      "Delivered.",
    ]);
    await openItem(page, "loan-period");
    await expect(sheet).toContainText("Decided: Four weeks");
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

    const sheet = await openItem(page, "loan-period");
    const letSave = await holdSaves(page);
    await sheet
      .getByRole("textbox", { name: "Your answer" })
      .fill("Five weeks");
    await sheet.getByRole("button", { name: "Save answer" }).click();

    await expect(sheet).toBeHidden();
    await letSave();
    await board.cli(
      "item",
      "--session",
      sid,
      "loan-period",
      JSON.stringify({ status: "done" }),
    );
    await poll(page);
    await page.locator("#finished-items-toggle").click();
    await expect(row.locator(".line-part")).toContainText([
      /^answered\s/,
      "“Five weeks”",
    ]);
    await openItem(page, "loan-period");
    await expect(sheet).toContainText("Decided: Five weeks");
  },
);

test(
  "a typed answer stays through polls, a refused save and the loss of its item",
  { tag: "@any-size" },
  async ({ page, board, sessions }) => {
    /* Too long for a phone's sheet to show the field below it without scrolling. */
    const why = "Members ask for more time with the longer books. ".repeat(30);
    const { sid } = await sessions.add({
      items: { "loan-period": { ...LOAN_PERIOD, why } },
    });
    await page.clock.install();
    const replies = await BoardReplies.of(page);
    await page.goto(`/#${sid}`);
    const row = rowOf(page, "loan-period");
    const sheet = await openItem(page, "loan-period");
    const heading = sheet.locator(".sheet-title");
    const answer = sheet.getByRole("textbox", { name: "Your answer" });
    const save = sheet.getByRole("button", { name: "Save answer" });
    await answer.fill("Five weeks, six in summer");

    await board.cli(
      "item",
      "--session",
      sid,
      "loan-period",
      JSON.stringify({ title: "How long is a loan?" }),
    );
    await replies.read();
    await expect(answer).toBeFocused();
    await expect(answer).toHaveValue("Five weeks, six in summer");
    await expect(heading, "the change waits").toHaveText(LOAN_PERIOD.title);
    await answer.blur();
    await expect(heading, "the held back change is drawn").toHaveText(
      "How long is a loan?",
    );
    await expect(row).toContainText("How long is a loan?");
    await expect(answer).toHaveValue("Five weeks, six in summer");

    let refuse!: () => void;
    const refused = new Promise<void>((resolve) => (refuse = resolve));
    await page.route(/\/user$/, async (route) => {
      await refused;
      await route.fulfill({ status: 500, json: { error: "out of order" } });
    });
    await save.click();
    await expect(sheet).toBeHidden();

    const sentence = "That change was not saved. Try again.";
    await inPhoneWindow(page, async () => {
      refuse();
      await expect(page.locator("#note")).toHaveText(sentence);
      expect(
        (await rectangleOf(page.locator("#note"))).bottom,
        "the note stands above the groups",
      ).toBeLessThanOrEqual(
        (await rectangleOf(page.locator("#items-needs"))).top,
      );
      await expect(sheet, "the refused answer comes back").toBeVisible();
      await expect(answer).toBeFocused();
      await expect(answer).toHaveValue("Five weeks, six in summer");
      const refusal = sheet.locator(".pane-foot .unsaved");
      await expect(refusal).toHaveText(sentence);
      await expect(row).toContainText(sentence);
      await expectScrolledIntoSight(sheet, answer);
      await expectAboveButtons(sheet, refusal);
    });

    await page.unroute(/\/user$/);
    /* The page asks for the board once the answer is saved, and only then lets go of the draft. */
    const reread = boardRead(page);
    await save.click();
    await expect(sheet).toBeHidden();
    await reread;

    await page.locator("#finished-items-toggle").click();
    await openItem(page, "loan-period");
    await sheet.getByRole("button", { name: "Change" }).click();
    await expect(answer, "the draft went with its answer").toHaveValue("");
    await answer.fill("Seven weeks");

    replies.change((reply) => changeSession(reply, sid, { items: [] }));
    await replies.read();
    await save.click();
    const lost = sheet.locator(".pane-foot .unsaved");
    await expect(lost).toContainText(
      "Copy your text before you leave this field.",
    );
    await expect(lost).toBeInViewport();
    await expect(answer).toHaveValue("Seven weeks");

    await save.blur();
    await expect(sheet).toContainText("This item is no longer on the board.");
    await expect(
      sheet.getByRole("button", { name: "Copy your text" }),
    ).toBeVisible();
    await expect(answer).toHaveValue("Seven weeks");
  },
);
