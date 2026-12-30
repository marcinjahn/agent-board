import { BoardReplies, changeSession } from "./board-replies";
import {
  leaveControl,
  openControl,
  terminalFocused,
  terminalShows,
} from "./control-view";
import { openSessionMenu, sessionMenu } from "./navigation";
import { sessionName } from "./overview";
import { standInForClipboard } from "./support/clipboard";
import { expect, test } from "./support/test";

for (const focus of ["the terminal", "the message box"] as const) {
  test(`a session that goes on under a new id is followed with the focus in ${focus}`, async ({
    page,
    sessions,
    terminal,
  }) => {
    const replies = await BoardReplies.of(page);
    const [old, next] = await sessions.addAll([{}, {}]);
    const without = (sid: string) => (reply: { sessions: { id: string }[] }) =>
      reply.sessions.splice(
        reply.sessions.findIndex(({ id }) => id === sid),
        1,
      );
    replies.change(without(next.sid));
    terminal.screen = "Before the move";
    await openControl(page, terminal, old.sid);
    const message = page.locator(
      '.message-box[data-place="control"] .message-text',
    );
    await message.fill("Not sent yet");
    if (focus === "the terminal") await page.locator("#terminal-frame").click();

    terminal.screen = "After the move";
    await test.step("the terminal is held while the session has no id", async () => {
      replies.change((reply) => {
        without(next.sid)(reply);
        changeSession(reply, old.sid, { live: false });
      });
      await replies.read();
      await expect(page.locator("#terminal-frame")).toBeVisible();
      expect(terminal.asked).toEqual([old.sid]);
    });

    replies.change((reply) => {
      without(old.sid)(reply);
      reply.moved = { [old.sid]: next.sid };
    });
    await replies.read();

    await expect(page).toHaveURL(new RegExp(`#${next.sid}/control$`));
    await expect.poll(() => terminal.asked).toEqual([old.sid, next.sid]);
    await terminalShows(page, "After the move");
    await expect(message).toHaveValue("Not sent yet");
    expect(await terminalFocused(page)).toBe(focus === "the terminal");
    if (focus === "the message box") await expect(message).toBeFocused();
    expect(
      terminal.frames("release"),
      "the size given up on the way",
    ).toHaveLength(0);
  });
}

test("after a followed move the reopened menu copies the new id", async ({
  page,
  sessions,
  terminal,
}) => {
  const copied = await standInForClipboard(page);
  const replies = await BoardReplies.of(page);
  const [old, next] = await sessions.addAll([{}, {}]);
  replies.change((reply) => {
    reply.sessions = reply.sessions.filter(({ id }) => id !== next.sid);
  });
  await openControl(page, terminal, old.sid);
  const entry = sessionMenu(page).locator("#copy-session-id");
  await openSessionMenu(page);
  await entry.click();
  await expect(entry).toHaveText("Copied");

  replies.change((reply) => {
    reply.sessions = reply.sessions.filter(({ id }) => id !== old.sid);
    reply.moved = { [old.sid]: next.sid };
  });
  await replies.read();
  await expect(page).toHaveURL(new RegExp(`#${next.sid}/control$`));
  await expect(sessionMenu(page)).toBeHidden();

  await openSessionMenu(page);
  await expect(entry).toHaveText("Copy session ID");
  await entry.click();
  await expect(entry).toHaveText("Copied");
  expect(await copied()).toEqual([old.sid, next.sid]);
});

test("on an Overview that keeps the old board, the menu copies the old session's own id", async ({
  page,
  isMobile,
  sessions,
  terminal,
}) => {
  const copied = await standInForClipboard(page);
  const replies = await BoardReplies.of(page);
  const [old, next] = await sessions.addAll([{}, {}]);
  await openControl(page, terminal, old.sid);
  await leaveControl(page, isMobile);
  /* A desk's address still names the Control view after its column is closed, and the page follows
     a session from there. */
  if (!isMobile) await page.goto(`/#${old.sid}`);
  const address = page.url();
  await page.clock.resume();

  /* The page keeps the old session's board as it was, so what shows that it has read of the move is
     the row of the new session in the list. */
  replies.change((reply) => {
    changeSession(reply, old.sid, { live: false, controllable: false });
    changeSession(reply, next.sid, {
      silenced: { since: new Date().toISOString() },
    });
    reply.moved = { [old.sid]: next.sid };
  });
  await expect(
    page
      .locator(`[id="tab-${next.sid}"]`)
      .getByRole("img", { name: "silenced", exact: true, includeHidden: true }),
  ).toHaveCount(1);
  expect(page.url()).toBe(address);

  await openSessionMenu(page);
  const entry = sessionMenu(page).locator("#copy-session-id");
  await entry.click();
  await expect(entry).toHaveText("Copied");
  expect(await copied()).toEqual([old.sid]);
});

test("a session followed without its terminal on screen opens none", async ({
  page,
  isMobile,
  sessions,
  terminal,
}, { project }) => {
  const replies = await BoardReplies.of(page);
  const [old, next] = await sessions.addAll([{}, {}]);
  await openControl(page, terminal, old.sid);
  await leaveControl(page, isMobile);
  const address = page.url();

  replies.change((reply) => {
    reply.sessions = reply.sessions.filter(({ id }) => id !== old.sid);
    reply.moved = { [old.sid]: next.sid };
  });
  await replies.read();

  await expect(page).toHaveURL(address.replace(old.sid, next.sid));
  await expect(sessionName(page, project.name)).toContainText(next.title);
  await expect(page.locator('.message-box[data-place="control"]')).toBeHidden();
  expect(terminal.asked).toEqual([old.sid]);
});
