import {
  leaveControl,
  openControl,
  returnToControl,
  terminalFocused,
} from "./control-view";
import { PhoneKeyboard } from "./phone-keyboard";
import { rectangleOf } from "./support/geometry";
import { expect, test, testOnKeptSession } from "./support/test";

const LINES = Array.from({ length: 40 }, (_, n) => `Shelf ${n + 1}`).join("\n");

testOnKeptSession(
  "the message box grows with its text and leaves the terminal its fewest rows",
  async ({ page, isMobile, keptSession: { sid }, terminal }) => {
    const keyboard = await PhoneKeyboard.of(page);
    await openControl(page, terminal, sid);
    const field = page.locator(
      '.message-box[data-place="control"] .message-text',
    );
    const frame = page.locator("#terminal-frame");
    const line = (await rectangleOf(field)).height;

    await field.click();
    if (isMobile) await keyboard.leaves({ height: 480, top: 0 });
    await page.clock.runFor(1000);
    await field.fill("Shelf 1\nShelf 2\nShelf 3");
    await page.clock.runFor(1000);
    const three = (await rectangleOf(field)).height;
    expect(three).toBeGreaterThan(line);

    await field.fill(LINES);
    await page.clock.runFor(1000);
    const row = await rectangleOf(frame.locator(".xterm-rows > div").first());
    expect((await rectangleOf(field)).height).toBeGreaterThan(three);
    expect((await rectangleOf(frame)).height).toBeGreaterThanOrEqual(
      5 * row.height,
    );
    expect(terminal.frames("fit").at(-1)!.rows).toBeGreaterThanOrEqual(5);

    await field.fill("");
    await page.clock.runFor(1000);
    expect((await rectangleOf(field)).height).toBe(line);
  },
);

testOnKeptSession(
  "Send gives the session the message and empties the box",
  { tag: "@any-size" },
  async ({ page, keptSession: { sid }, terminal }) => {
    await openControl(page, terminal, sid);
    const field = page.locator(
      '.message-box[data-place="control"] .message-text',
    );

    await field.fill("Three weeks, please.\nAnd four for members.");
    await page
      .locator('.message-box[data-place="control"] .message-send')
      .click();
    await expect(field).toHaveValue("");
    await field.fill("Thank you");
    await field.press("Control+Enter");
    await expect(field).toHaveValue("");

    await expect
      .poll(() => terminal.frames("message"))
      .toEqual([
        {
          type: "message",
          text: "Three weeks, please.\nAnd four for members.",
        },
        { type: "message", text: "Thank you" },
      ]);
    expect(await terminalFocused(page)).toBe(false);
  },
);

testOnKeptSession(
  "the message box keeps its text while another view is shown",
  async ({ page, isMobile, keptSession: { sid }, terminal }) => {
    await openControl(page, terminal, sid);
    const field = page.locator(
      '.message-box[data-place="control"] .message-text',
    );
    await field.fill("Not sent yet");

    await leaveControl(page, isMobile);
    await returnToControl(page, isMobile);

    await expect(field).toHaveValue("Not sent yet");
    expect(terminal.frames("message")).toEqual([]);
  },
);

test(
  "a message not sent never shows in another session's box",
  { tag: "@any-size" },
  async ({ page, sessions, terminal }) => {
    const [first, second] = await sessions.addAll([{}, {}]);
    await openControl(page, terminal, first.sid);
    const field = page.locator(
      '.message-box[data-place="control"] .message-text',
    );
    await field.fill("For the first session");

    await page.evaluate((sid) => {
      location.hash = `#${sid}/control`;
    }, second.sid);

    await expect.poll(() => terminal.asked).toEqual([first.sid, second.sid]);
    await expect(field).toHaveValue("");
  },
);
