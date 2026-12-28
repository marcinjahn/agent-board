import { BoardReplies, changeSession } from "./board-replies";
import {
  leaveControl,
  openControl,
  terminalFocused,
  terminalShows,
} from "./control-view";
import { sessionName } from "./overview";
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
    const message = page.locator("#message-text");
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
  await expect(page.locator("#message-box")).toBeHidden();
  expect(terminal.asked).toEqual([old.sid]);
});
