/* What the page shows and refuses while its host does not answer. */

import type { Page } from "@playwright/test";

import { openAgain, openFirst } from "./kept-page";
import { openItem, poll, rowOf } from "./overview";
import { expectBuild } from "./support/stand-in-host";
import { expect, testOnStandInHost as test } from "./support/test";

const ITEMS = {
  "loan-period": { kind: "decision", title: "How long is a loan?" },
};

const START_COMMAND = "systemctl --user start agent-board.service";

/** The page's one line on its host: the note above a desk's lists, or a line of the phone's bar. */
const awayLine = (page: Page, isMobile: boolean) =>
  page.locator(isMobile ? "#bar-note" : "#note");

const awayWords = (isMobile: boolean) =>
  isMobile ? "Reconnecting…" : START_COMMAND;

async function expectReached(page: Page, isMobile: boolean): Promise<void> {
  if (isMobile) await expect(page.locator("#phone-bar")).toBeVisible();
  await expect(page.getByText(awayWords(isMobile))).toHaveCount(0);
}

test("an open without the host shows the board last read, and how old it is, until the host answers", async ({
  context,
  host,
  sessions,
  isMobile,
}) => {
  const { sid } = await sessions.add({ items: ITEMS });
  await (await openFirst(context)).page.close();
  await context.clock.fastForward("05:00");
  host.stop();

  const { page, loads } = await openAgain(context, `/#${sid}`);

  await expectBuild(page, "first");
  await expect(rowOf(page, "loan-period")).toBeVisible();
  const age = page.getByText("Last read 5 min ago");
  await expect(age).toBeVisible();
  await expect(awayLine(page, isMobile)).toContainText(awayWords(isMobile));

  if (isMobile) {
    await page.locator("#sessions-back").click();
    await expect(page.locator("#bar-away")).toHaveText(
      "Reconnecting… · Last read 5 min ago",
    );
    await page.locator(`[id="tab-${sid}"]`).click();
    await expect(rowOf(page, "loan-period")).toBeVisible();
  }

  host.start();
  await poll(page);

  await expectReached(page, isMobile);
  await expect(age).toHaveCount(0);
  await expect(rowOf(page, "loan-period")).toBeVisible();
  expect(loads()).toBe(1);
});

for (const { what, leave } of [
  { what: "is stopped", leave: "stop" },
  { what: "has a proxy that answers for it", leave: "answerBadGateway" },
] as const)
  test(`the page says that its host ${what} for as long as that lasts`, async ({
    context,
    host,
    sessions,
    isMobile,
  }) => {
    const { sid } = await sessions.add({ items: ITEMS });
    const { page } = await openFirst(context, `/#${sid}`);
    await expect(rowOf(page, "loan-period")).toBeVisible();
    await expectReached(page, isMobile);

    for (let round = 0; round < 2; round++) {
      host[leave]();
      await poll(page);
      await expect(awayLine(page, isMobile)).toContainText(awayWords(isMobile));
      await expect(rowOf(page, "loan-period")).toBeVisible();

      host.start();
      await poll(page);
      await expectReached(page, isMobile);
    }
  });

test("a host that takes the question for the board and never answers counts as away after ten seconds", async ({
  context,
  host,
  sessions,
  isMobile,
}) => {
  const { sid } = await sessions.add({ items: ITEMS });
  const { page } = await openFirst(context, `/#${sid}`);
  await expect(rowOf(page, "loan-period")).toBeVisible();
  const release = host.hold(/^\/api\/board$/);
  const asked = page.waitForRequest(/\/api\/board(\?|$)/);
  await poll(page);
  await asked;

  await page.clock.runFor(7900);
  await expectReached(page, isMobile);
  await page.clock.runFor(2100);
  await expect(awayLine(page, isMobile)).toContainText(awayWords(isMobile));

  release();
  await poll(page);
  await expectReached(page, isMobile);
});

test("a write is refused at once while the host is away, and works without a reload once it is back", async ({
  board,
  context,
  host,
  sessions,
}) => {
  const { sid } = await sessions.add({ items: ITEMS });
  const { page, loads } = await openFirst(context, `/#${sid}`);
  const writes: string[] = [];
  page.on("request", (request) => {
    if (request.method() !== "GET" && request.url().endsWith("/user"))
      writes.push(request.url());
  });
  const sheet = await openItem(page, "loan-period");
  const answer = sheet.getByRole("textbox", { name: "Your answer" });
  await answer.fill("Five weeks");
  const save = sheet.getByRole("button", { name: "Save answer" });
  await expect(save).toBeEnabled();

  host.stop();
  await poll(page);
  await expect(save).toBeDisabled();
  await expect(save).toHaveAccessibleDescription("The host is not reached.");
  await save.click({ force: true });
  await expect(sheet).toBeVisible();
  await expect(answer).toHaveValue("Five weeks");
  expect(writes).toEqual([]);

  host.start();
  await poll(page);
  await expect(save).toBeEnabled();
  await save.click();

  await expect(sheet).toBeHidden();
  await poll(page);
  await page.locator("#finished-items-toggle").click();
  await openItem(page, "loan-period");
  await expect(sheet).toContainText("Your answer: Five weeks");
  const stored = await board.request(`api/sessions/${sid}`);
  expect(JSON.stringify(stored)).toContain('"answer":"Five weeks"');
  expect(writes).toHaveLength(1);
  expect(loads()).toBe(1);
});
