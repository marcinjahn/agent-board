import type { Page } from "@playwright/test";

import { openControl, runUntil, terminalShows } from "./control-view";
import type { Frame, ScriptedTerminal } from "./support/scripted-terminal";
import { expect, test } from "./support/test";

const PROMPT = "\x1b[?2004hReady\r\n❯ ";

const PIXEL =
  "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==";

const picture = (name: string) => ({
  name,
  mimeType: "image/png",
  buffer: Buffer.from(PIXEL, "base64"),
});

const pasted = (path: string) => `\x1b[200~${path}\x1b[201~`;

type Answer = { status?: number; json: object };

/** Answers the images the page gives the server, and keeps what it gave. */
async function takeImages(page: Page, answer: (count: number) => Answer) {
  const given: { data: string }[] = [];
  await page.route("**/api/sessions/*/images", async (route) => {
    given.push(route.request().postDataJSON());
    await route.fulfill(answer(given.length));
  });
  return given;
}

/**
 * What the page sent, bytes as text: without the size it asked for, and with a hold on the prompt,
 * which the page repeats for as long as it needs it, only where it begins.
 */
function sent(terminal: ScriptedTerminal): (Frame | string)[] {
  let held = false;
  return terminal.received.flatMap<Frame | string>((one) => {
    if (Buffer.isBuffer(one)) return [one.toString()];
    if (one.type === "fit" || (one.type === "holdPrompt" && held)) return [];
    if (one.type === "holdPrompt") held = true;
    if (one.type === "releasePrompt") held = false;
    return [one];
  });
}

async function addPending(page: Page, names: string[]) {
  /* With text in the box a chosen image waits for Send. */
  await page.locator("#message-text").fill("Which cover is better?");
  const chooser = page.waitForEvent("filechooser");
  await page.getByRole("button", { name: "Add images" }).click();
  await (await chooser).setFiles(names.map(picture));
  await expect(page.locator(".pending-image .pending-name")).toHaveText(names);
  await runUntil(page, "the row of pending images shows", () =>
    page.locator("#pending-images").isVisible(),
  );
}

test("chosen images wait in a row, can be removed, and go before the message in their order", async ({
  page,
  sessions,
  terminal,
}) => {
  const given = await takeImages(page, (count) => ({
    json: { path: `/images/cover-${count}.png` },
  }));
  const { sid } = await sessions.add();
  terminal.screen = PROMPT;
  await openControl(page, terminal, sid);

  await addPending(page, ["red.png", "torn.png", "blue.png"]);
  expect(given).toHaveLength(0);

  await page.getByRole("button", { name: "Remove image 2" }).click();
  await expect(page.locator(".pending-image .pending-name")).toHaveText([
    "red.png",
    "blue.png",
  ]);

  await page.locator("#message-send").click();
  for (const number of [1, 2]) {
    await runUntil(page, `image ${number} is put into the prompt`, () =>
      terminal.typed().includes(pasted(`/images/cover-${number}.png`)),
    );
    expect(terminal.frames("message"), "sent before its images").toEqual([]);
    terminal.send(`[Image #${number}] `);
  }
  await runUntil(
    page,
    "the message is sent",
    () => terminal.frames("message").length > 0,
  );

  await expect
    .poll(() => sent(terminal))
    .toEqual([
      { type: "holdPrompt" },
      pasted("/images/cover-1.png"),
      pasted("/images/cover-2.png"),
      { type: "message", text: "Which cover is better?" },
      { type: "releasePrompt" },
    ]);
  expect(given).toEqual([{ data: PIXEL }, { data: PIXEL }]);
  await expect(page.locator(".pending-image")).toHaveCount(0);
  await expect(page.locator("#message-text")).toHaveValue("");
});

test("an image the server refuses is kept with the reason, and so is the message", async ({
  page,
  sessions,
  terminal,
}) => {
  const reason = "this cage cannot read the board's images directory";
  await takeImages(page, () => ({ status: 409, json: { error: reason } }));
  const { sid } = await sessions.add();
  terminal.screen = PROMPT;
  await openControl(page, terminal, sid);
  await addPending(page, ["red.png", "blue.png"]);

  await page.locator("#message-send").click();
  await runUntil(
    page,
    "the page says why",
    async () => (await page.locator(".pending-image[data-state=failed]").count()) > 0,
  );

  const rows = page.locator(".pending-image");
  await expect(rows).toHaveCount(2);
  await expect(rows.first()).toHaveAttribute("data-state", "failed");
  await expect(rows.first()).toContainText(`failed: ${reason}`);
  await expect(page.locator("#image-status")).toContainText(reason);
  await expect(page.locator("#message-text")).toHaveValue(
    "Which cover is better?",
  );
  await expect(page.locator("#message-send")).toBeEnabled();
  expect(terminal.frames("message")).toEqual([]);
  expect(terminal.typed()).toBe("");
});

test("an image dropped on the terminal goes into the prompt at once, one dropped on the message box waits", async ({
  page,
  isMobile,
  sessions,
  terminal,
}) => {
  test.skip(isMobile, "files are dropped with a mouse");
  await takeImages(page, (count) => ({
    json: { path: `/images/cover-${count}.png` },
  }));
  const { sid } = await sessions.add();
  terminal.screen = PROMPT;
  await openControl(page, terminal, sid);
  await terminalShows(page, "❯");

  const drop = async (target: string, name: string) => {
    const dataTransfer = await page.evaluateHandle(
      ({ name, data }) => {
        const bytes = Uint8Array.from(atob(data), (c) => c.charCodeAt(0));
        const transfer = new DataTransfer();
        transfer.items.add(new File([bytes], name, { type: "image/png" }));
        return transfer;
      },
      { name, data: PIXEL },
    );
    for (const type of ["dragenter", "dragover", "drop"])
      await page.locator(target).dispatchEvent(type, { dataTransfer });
  };

  await drop("#message-box", "waits.png");
  await expect(page.locator(".pending-name")).toHaveText(["waits.png"]);
  await page.clock.runFor(1000);
  expect(sent(terminal)).toEqual([]);

  await drop("#terminal-frame", "at-once.png");
  await runUntil(page, "the image is put into the prompt", () =>
    terminal.typed().includes(pasted("/images/cover-1.png")),
  );
  await expect(page.locator(".pending-name")).toHaveText(["waits.png"]);
  expect(terminal.frames("message")).toEqual([]);
});
