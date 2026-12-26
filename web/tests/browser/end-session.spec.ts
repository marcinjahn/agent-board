import type { Page } from "@playwright/test";

import { BoardReplies, changeSession } from "./board-replies";
import { openControl, runUntil } from "./control-view";
import { expect, test } from "./support/test";

async function countEndings(page: Page, status = 200, json: object = {}) {
  const asked: string[] = [];
  await page.route("**/api/sessions/*/ending", async (route) => {
    asked.push(new URL(route.request().url()).pathname);
    await route.fulfill({ status, json });
  });
  return asked;
}

/** The buttons stand beside the terminal at a desk and in the session's menu on a phone. */
async function showEndControl(page: Page, isMobile: boolean) {
  if (isMobile) await page.locator("#control-menu").tap();
  await expect(page.locator("#control-actions")).toBeVisible();
}

test("End session asks first, and forgets the question when nobody answers", async ({
  page,
  isMobile,
  sessions,
  terminal,
}) => {
  const asked = await countEndings(page);
  const { sid, title } = await sessions.add();
  await openControl(page, terminal, sid);
  await showEndControl(page, isMobile);
  const end = page.getByRole("button", { name: "End session", exact: true });
  const confirm = page.getByRole("button", { name: `End ${title}?` });

  await end.click();
  await expect(confirm).toBeVisible();
  await page.getByRole("button", { name: "Cancel", exact: true }).click();
  await expect(confirm).toHaveCount(0);

  await end.click();
  await page.clock.runFor(4900);
  await expect(confirm).toBeVisible();
  await page.clock.runFor(100);
  await expect(confirm).toHaveCount(0);
  await expect(end).toBeVisible();
  expect(asked).toEqual([]);
});

for (const { ending, polls } of [
  { ending: "a session that ends when asked", polls: 1 },
  { ending: "a session that has to be stopped by force", polls: 8 },
]) {
  test(`${ending} is shown as ending until it has ended`, async ({
    page,
    isMobile,
    sessions,
    terminal,
  }) => {
    const replies = await BoardReplies.of(page);
    const asked = await countEndings(page, 200, {
      ending: { state: "ending" },
    });
    const { sid, title } = await sessions.add();
    await openControl(page, terminal, sid);
    await showEndControl(page, isMobile);
    replies.change((reply) =>
      changeSession(reply, sid, { ending: { state: "ending" } }),
    );

    await page.getByRole("button", { name: "End session", exact: true }).click();
    await page.getByRole("button", { name: `End ${title}?` }).click();

    const status = page.locator("#control-actions .end-status");
    await expect(status).toHaveText("Ending…");
    for (let poll = 0; poll < polls; poll += 1) {
      terminal.tell({ type: "alive" });
      await replies.read();
      await expect(status).toHaveText("Ending…");
      await expect(page.locator("#message-text")).toBeDisabled();
      await expect(page.locator("#message-send")).toBeDisabled();
    }
    expect(asked).toEqual([`/api/sessions/${sid}/ending`]);

    replies.change((reply) =>
      changeSession(reply, sid, { live: false, controllable: false }),
    );
    terminal.tell({ type: "ended" });
    await replies.read();

    /* A desk keeps the terminal's bar, which says it; a phone has nothing but the sentence. */
    await expect(
      page.locator(isMobile ? "#control-hint" : "#control-state"),
    ).toHaveText("This session has ended.");
    await expect(page.locator("#terminal-frame")).toBeHidden();
    await expect(page.locator("#message-box")).toBeHidden();
    await expect(page.locator("#control-actions button")).toHaveCount(0);
  });
}

test("an ending that fails says why and can be asked for again", async ({
  page,
  isMobile,
  sessions,
  terminal,
}) => {
  const replies = await BoardReplies.of(page);
  await countEndings(page);
  const { sid, title } = await sessions.add();
  await openControl(page, terminal, sid);
  await showEndControl(page, isMobile);
  replies.change((reply) =>
    changeSession(reply, sid, {
      ending: { state: "failed", reason: "podman is missing" },
    }),
  );

  await page.getByRole("button", { name: "End session", exact: true }).click();
  await page.getByRole("button", { name: `End ${title}?` }).click();
  const reason = page.locator("#control-actions .end-reason");
  await runUntil(page, "the page says why", async () =>
    (await reason.count()) > 0,
  );

  await expect(reason).toHaveText(
    "Could not end this session: podman is missing",
  );
  await expect(
    page.getByRole("button", { name: "End session", exact: true }),
  ).toBeVisible();
  await expect(page.locator("#message-send")).toBeEnabled();
});
