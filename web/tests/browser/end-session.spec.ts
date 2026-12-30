import type { Page } from "@playwright/test";

import { BoardReplies, changeSession } from "./board-replies";
import { openControl, runUntil } from "./control-view";
import {
  closeSessionMenu,
  menuButton,
  openSessionMenu,
  placeButton,
  sessionMenu,
} from "./navigation";
import { rowOf, shelves } from "./overview";
import { rectangleOf, scrollOf } from "./support/geometry";
import { expect, test } from "./support/test";

async function countEndings(page: Page, status = 200, json: object = {}) {
  const asked: string[] = [];
  await page.route("**/api/sessions/*/ending", async (route) => {
    asked.push(new URL(route.request().url()).pathname);
    await route.fulfill({ status, json });
  });
  return asked;
}

test("End session asks first, and forgets the question when nobody answers", async ({
  page,
  sessions,
  terminal,
}) => {
  const asked = await countEndings(page);
  const { sid, title } = await sessions.add();
  await openControl(page, terminal, sid);
  await openSessionMenu(page);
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

test("a session that has to be stopped by force is shown as ending until it has ended", async ({
  page,
  isMobile,
  sessions,
  terminal,
}) => {
  const replies = await BoardReplies.of(page);
  const asked = await countEndings(page, 200, {
    ending: { state: "ending" },
  });
  const { sid, title } = await sessions.add({ items: shelves(1) });
  await openControl(page, terminal, sid);
  /* With text in the box, only the ending can disable Send. */
  await page
    .locator('.message-box[data-place="control"] .message-text')
    .fill("One more shelf.");
  await openSessionMenu(page);
  replies.change((reply) =>
    changeSession(reply, sid, { ending: { state: "ending" } }),
  );

  await page.getByRole("button", { name: "End session", exact: true }).click();
  await page.getByRole("button", { name: `End ${title}?` }).click();

  const status = page.locator("#control-actions .end-status");
  await expect(status).toHaveText("Ending…");
  for (let poll = 0; poll < 8; poll += 1) {
    terminal.tell({ type: "alive" });
    await replies.read();
    await expect(status).toHaveText("Ending…");
    await expect(
      page.locator('.message-box[data-place="control"] .message-text'),
    ).toBeDisabled();
    await expect(
      page.locator('.message-box[data-place="control"] .message-send'),
    ).toBeDisabled();
  }
  expect(asked).toEqual([`/api/sessions/${sid}/ending`]);

  replies.change((reply) =>
    changeSession(reply, sid, { live: false, controllable: false }),
  );
  terminal.tell({ type: "ended" });
  await replies.read();

  /* An ended session has no Control. A desk says so in the session's header. A phone goes to the
     items, and its top bar says it. */
  if (isMobile) {
    await expect(placeButton(page, "items")).toHaveAttribute(
      "aria-current",
      "true",
    );
    await expect(rowOf(page, "shelf-01")).toBeVisible();
    await expect(placeButton(page, "control")).toHaveCount(0);
    await expect(page.locator("#bar-label")).toBeVisible();
    await expect(page.locator("#bar-label")).toHaveText("Ended");
  } else {
    const why = page.locator("#session .no-terminal");
    await expect(why).toBeVisible();
    await expect(why).toHaveText("This session has ended.");
  }
  await expect(page.locator("#control")).toBeHidden();
  await expect(page.locator("#terminal-frame")).toBeHidden();
  await expect(page.locator('.message-box[data-place="control"]')).toBeHidden();
  await expect(sessionMenu(page)).toBeHidden();
  await openSessionMenu(page);
  await expect(sessionMenu(page).locator("#archive")).toHaveText(
    "Archive session",
  );
  await expect(page.locator("#control-actions button")).toHaveCount(0);
});

const PAUSE = {
  state: "paused",
  forced: false,
  words: "Paused",
  askedAt: "2026-03-04T09:00:00Z",
  pausedAt: "2026-03-04T09:01:00Z",
};

test(
  "End session of a paused session says that it ends the pause too",
  { tag: "@any-size" },
  async ({ page, sessions }) => {
    const replies = await BoardReplies.of(page);
    const { sid } = await sessions.add();
    replies.change((reply) => changeSession(reply, sid, { pause: PAUSE }));
    await page.goto(`/#${sid}`);
    await openSessionMenu(page);
    await expect(sessionMenu(page).locator("#end-session")).toHaveText(
      "End session",
    );
    await expect(sessionMenu(page).locator("#end-says")).toHaveText(
      "Ends the pause too",
    );
  },
);

test(
  "the pause of a session that does not run is given up after a question",
  { tag: "@any-size" },
  async ({ page, sessions }) => {
    const replies = await BoardReplies.of(page);
    const asked = await countEndings(page, 200, { pauseEnded: true });
    const { sid, title } = await sessions.add();
    const over = { live: false, controllable: false };
    replies.change((reply) =>
      changeSession(
        reply,
        sid,
        asked.length ? over : { ...over, pause: PAUSE },
      ),
    );
    await page.goto(`/#${sid}`);
    await openSessionMenu(page);
    const giveUp = page.getByRole("button", {
      name: "Give up the pause",
      exact: true,
    });
    await giveUp.click();
    expect(asked).toEqual([]);

    await page
      .getByRole("button", { name: `Give up the pause of ${title}?` })
      .click();
    await expect.poll(() => asked).toEqual([`/api/sessions/${sid}/ending`]);
    await expect(giveUp).toHaveCount(0);
    await expect(
      page.locator("#session .state-label .visually-hidden"),
    ).toHaveText(/^Session ended, last active /);
  },
);

test("what went wrong with a session stands in words beside its sign, in its header", async ({
  page,
  isMobile,
  sessions,
}) => {
  if (isMobile) await page.setViewportSize({ width: 320, height: 568 });
  const replies = await BoardReplies.of(page);
  const { sid } = await sessions.add({ items: shelves(1) });
  replies.change((reply) =>
    changeSession(reply, sid, {
      ending: { state: "failed", reason: "podman is missing" },
    }),
  );
  await page.goto(`/#${sid}`);

  const header = page.locator("#session");
  const trouble = header.locator(
    isMobile ? ".head-quiet > .head-trouble" : ".state-line > .head-trouble",
  );
  await expect(trouble).toBeVisible();
  await expect(trouble).toHaveText("Could not be ended");
  await expect(trouble).toHaveClass(/\bbad\b/);
  const sign = trouble.locator(".trouble");
  await expect(sign).toBeVisible();
  await expect(sign).toHaveAttribute("aria-hidden", "true");
  const words = await rectangleOf(trouble);
  const box = await rectangleOf(header);
  expect(words.left).toBeGreaterThanOrEqual(box.left);
  expect(words.right).toBeLessThanOrEqual(box.right);
  expect(words.bottom).toBeLessThanOrEqual(box.bottom);
  expect((await scrollOf(trouble)).width).toBeLessThanOrEqual(
    Math.ceil(words.width),
  );
});

test("an ending that fails says why, also with the menu closed, and can be asked for again", async ({
  page,
  sessions,
  terminal,
}) => {
  const replies = await BoardReplies.of(page);
  await countEndings(page);
  const { sid, title } = await sessions.add();
  await openControl(page, terminal, sid);
  /* Send is ready only with text, so that it can show that the session takes messages again. */
  await page
    .locator('.message-box[data-place="control"] .message-text')
    .fill("One more shelf.");
  await openSessionMenu(page);
  replies.change((reply) =>
    changeSession(reply, sid, {
      ending: { state: "failed", reason: "podman is missing" },
    }),
  );

  await page.getByRole("button", { name: "End session", exact: true }).click();
  await page.getByRole("button", { name: `End ${title}?` }).click();
  const reason = page.locator("#control-actions .end-reason");
  await runUntil(
    page,
    "the page says why",
    async () => (await reason.count()) > 0,
  );

  await expect(reason).toHaveText(
    "Could not end this session: podman is missing",
  );
  await expect(
    page.getByRole("button", { name: "End session", exact: true }),
  ).toBeVisible();
  await expect(
    page.locator('.message-box[data-place="control"] .message-send'),
  ).toBeEnabled();

  await closeSessionMenu(page);
  await expect(page.locator("#end-note")).toBeVisible();
  await expect(page.locator("#end-note")).toHaveText(
    "Could not end this session: podman is missing",
  );
});
