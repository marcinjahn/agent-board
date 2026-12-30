import type { Page, Route } from "@playwright/test";

import {
  leaveControl,
  openControl,
  resizeWindow,
  returnToControl,
  runUntil,
  terminalRows,
  terminalShows,
} from "./control-view";
import { PhoneKeyboard } from "./phone-keyboard";
import type { Frame, ScriptedTerminal } from "./support/scripted-terminal";
import { SharedSession } from "./support/shared-session";
import { expect, test, testOnKeptSession } from "./support/test";
import { useWideFont } from "./support/wide-font";

const PROMPT = "\x1b[?2004hReady\r\n❯ ";

const PIXEL =
  "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==";

const picture = (name: string) => ({
  name,
  mimeType: "image/png",
  buffer: Buffer.from(PIXEL, "base64"),
});

const pasted = (path: string) => `\x1b[200~${path}\x1b[201~`;

const TEXT = "Which cover is better?";

/* Past every settle time of the page. */
const SETTLED_MS = 1500;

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
function sent({
  received,
}: Pick<ScriptedTerminal, "received">): (Frame | string)[] {
  let held = false;
  return received.flatMap<Frame | string>((one) => {
    if (Buffer.isBuffer(one)) return [one.toString()];
    if (["fit", "wantSize"].includes(one.type)) return [];
    if (one.type === "holdPrompt" && held) return [];
    if (one.type === "holdPrompt") held = true;
    if (one.type === "releasePrompt") held = false;
    return [one];
  });
}

/** A prompt box too small for its draft, of which `hidden` rows are out of view, cursor at the end. */
function cutOffBox(hidden: number, rows: string[]): string {
  const rule = "\u2500".repeat(20);
  const above = `\u2500\u2500\u2500 \u2191 ${hidden} more ${rule}`;
  const end = `\x1b[A\x1b[${rows.at(-1)!.length + 1}G`;
  return [above, ...rows, rule].join("\r\n") + end;
}

async function addPending(page: Page, names: string[]) {
  /* With text in the box a chosen image waits for Send. */
  await page
    .locator('.message-box[data-place="control"] .message-text')
    .fill(TEXT);
  const chooser = page.waitForEvent("filechooser");
  await page.getByRole("button", { name: "Add images" }).click();
  await (await chooser).setFiles(names.map(picture));
  await expect(page.locator(".pending-image .pending-name")).toHaveText(names);
  await runUntil(page, "the row of pending images shows", () =>
    page.locator("#pending-images").isVisible(),
  );
}

testOnKeptSession(
  "chosen images wait in a row, can be removed, and go in their order behind a cut-off draft, before the message",
  async ({ page, keptSession: { sid }, terminal }) => {
    const given = await takeImages(page, (count) => ({
      json: { path: `/images/cover-${count}.png` },
    }));
    const draft = ["  eleven twelve", "  thirteen", "  fourteen"];
    terminal.screen = `\x1b[?2004hReady\r\n${cutOffBox(6, draft)}`;
    await openControl(page, terminal, sid);

    await addPending(page, ["red.png", "torn.png", "blue.png"]);
    expect(given).toHaveLength(0);

    await page.getByRole("button", { name: "Remove image 2" }).click();
    await expect(page.locator(".pending-image .pending-name")).toHaveText([
      "red.png",
      "blue.png",
    ]);

    await page
      .locator('.message-box[data-place="control"] .message-send')
      .click();
    let labels = "  ";
    for (const number of [1, 2]) {
      await runUntil(page, `image ${number} is put into the prompt`, () =>
        terminal.typed().includes(pasted(`/images/cover-${number}.png`)),
      );
      expect(terminal.frames("message"), "sent before its images").toEqual([]);
      labels += `[Image #${number}] `;
      const toTheBoxTop = "\x1b[3A\r\x1b[J";
      terminal.send(toTheBoxTop + cutOffBox(7, [...draft.slice(1), labels]));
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
    await expect(
      page.locator('.message-box[data-place="control"] .message-text'),
    ).toHaveValue("");
  },
);

testOnKeptSession(
  "an image the server refuses is kept with the reason, and so is the message",
  async ({ page, keptSession: { sid }, terminal }) => {
    const reason = "this cage cannot read the board's images directory";
    await takeImages(page, () => ({ status: 409, json: { error: reason } }));
    terminal.screen = PROMPT;
    await openControl(page, terminal, sid);
    await addPending(page, ["red.png", "blue.png"]);

    await page
      .locator('.message-box[data-place="control"] .message-send')
      .click();
    await runUntil(
      page,
      "the page says why",
      async () =>
        (await page.locator(".pending-image[data-state=failed]").count()) > 0,
    );

    const rows = page.locator(".pending-image");
    await expect(rows).toHaveCount(2);
    await expect(rows.first()).toHaveAttribute("data-state", "failed");
    await expect(rows.first()).toContainText(`failed: ${reason}`);
    await expect(page.locator("#image-status")).toContainText(reason);
    await expect(
      page.locator('.message-box[data-place="control"] .message-text'),
    ).toHaveValue("Which cover is better?");
    await expect(
      page.locator('.message-box[data-place="control"] .message-send'),
    ).toBeEnabled();
    expect(terminal.frames("message")).toEqual([]);
    expect(terminal.typed()).toBe("");
  },
);

testOnKeptSession(
  "an image dropped on the terminal goes into the prompt at once, one dropped on the message box waits",
  async ({ page, isMobile, keptSession: { sid }, terminal }) => {
    test.skip(isMobile, "files are dropped with a mouse");
    await takeImages(page, (count) => ({
      json: { path: `/images/cover-${count}.png` },
    }));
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

    await drop('.message-box[data-place="control"]', "waits.png");
    await expect(page.locator(".pending-name")).toHaveText(["waits.png"]);
    await page.clock.runFor(1000);
    expect(sent(terminal)).toEqual([]);

    await drop("#terminal-frame", "at-once.png");
    await runUntil(page, "the image is put into the prompt", () =>
      terminal.typed().includes(pasted("/images/cover-1.png")),
    );
    await expect(page.locator(".pending-name")).toHaveText(["waits.png"]);
    expect(terminal.frames("message")).toEqual([]);
  },
);

test("images that wait are still there after the other view, and not in another session", async ({
  page,
  isMobile,
  sessions,
  terminal,
}) => {
  const given = await takeImages(page, () => ({
    json: { path: "/images/cover-1.png" },
  }));
  const [first, second] = await sessions.addAll([{}, {}]);
  terminal.screen = PROMPT;
  await openControl(page, terminal, first.sid);
  await addPending(page, ["red.png", "blue.png"]);
  const names = page.locator(".pending-image .pending-name");

  await leaveControl(page, isMobile);
  await returnToControl(page, isMobile);
  await expect(names).toHaveText(["red.png", "blue.png"]);
  await expect(page.locator("#pending-images")).toBeVisible();

  await page.evaluate((sid) => {
    location.hash = `#${sid}/control`;
  }, second.sid);
  await expect.poll(() => terminal.asked.at(-1)).toBe(second.sid);
  await expect(page.locator(".pending-image")).toHaveCount(0);
  await expect(page.locator("#pending-images")).toBeHidden();
  expect(given).toHaveLength(0);
});

/** Lets a long time pass on the page's clock, with the terminal showing that it is still there. */
async function passTime(page: Page, terminal: ScriptedTerminal, ms: number) {
  /* Two steps without a sign of life stay under the ten seconds after which the page gives up. */
  const step = 4000;
  for (let left = ms; left > 0; left -= step) {
    await page.clock.runFor(Math.min(left, step));
    terminal.tell({ type: "alive" });
  }
}

/** The status line says `sentence`, and all of it can be read, at once or by scrolling. */
async function expectStatus(page: Page, sentence: string) {
  const text = page.locator(".image-status-text");
  await expect(text).toHaveText(sentence);
  await expect(text).toBeInViewport({ ratio: 1 });
  const whole = await text.evaluate((element) => {
    element.scrollTop = element.scrollHeight;
    const scrolls = ["auto", "scroll"].includes(
      getComputedStyle(element).overflowY,
    );
    const hidden =
      element.scrollHeight - element.clientHeight - element.scrollTop;
    return (
      element.scrollHeight <= element.clientHeight || (scrolls && hidden < 1)
    );
  });
  expect(whole, `"${sentence}" can be read to its end`).toBe(true);
}

/** Sends a message with one image and waits until the image's path is pasted. */
async function sendOneImage(
  page: Page,
  terminal: ScriptedTerminal,
  sid: string,
) {
  const given = await takeImages(page, (count) => ({
    json: { path: `/images/cover-${count}.png` },
  }));
  terminal.screen = PROMPT;
  await openControl(page, terminal, sid);
  await addPending(page, ["red.png"]);
  await page
    .locator('.message-box[data-place="control"] .message-send')
    .click();
  await runUntil(page, "the image is put into the prompt", () =>
    terminal.typed().includes(pasted("/images/cover-1.png")),
  );
  return given;
}

const LOOK = "Image not confirmed: look for [Image #N] in the terminal.";

const NOT_CHECKED =
  `${LOOK} The board could not check whether the session took it. Your message was not sent; ` +
  "it and your images are kept. If the label shows within a minute and nothing more is typed or " +
  "changed, they go out by themselves.";

const NOT_SEEN =
  `${LOOK} The board did not see it within 10 seconds, but it may be in the session's prompt. ` +
  "Your message was not sent; it and your images are kept. If the label shows within a minute " +
  "and nothing is typed or changed, they go out by themselves.";

/**
 * Ends the wait for the image's label. With a key typed during the wait, the board cannot check
 * whether the session took the image; without one, it did not see the label.
 */
async function sendWithoutAnAnswer(
  page: Page,
  terminal: ScriptedTerminal,
  sid: string,
  typed: string,
) {
  const given = await sendOneImage(page, terminal, sid);
  if (typed) {
    await page.locator("#terminal-frame textarea").focus();
    await page.keyboard.press(typed);
  }
  await expect
    .poll(() => terminal.typed())
    .toBe(pasted("/images/cover-1.png") + typed);
  await passTime(page, terminal, 11_000);
  await expectStatus(page, typed ? NOT_CHECKED : NOT_SEEN);
  await expect(page.locator(".pending-state-words")).toHaveText(
    "not confirmed",
  );
  return given;
}

/** How many lines the status line's `start` takes. */
async function statusLines(page: Page, start: string): Promise<number> {
  return page.locator(".image-status-text").evaluate((element, length) => {
    const range = document.createRange();
    range.setStart(element.firstChild!, 0);
    range.setEnd(element.firstChild!, length);
    return new Set([...range.getClientRects()].map(({ top }) => top)).size;
  }, start.length);
}

const WARNING =
  "This image may already be in the session's prompt: look at the terminal for [Image #N]. " +
  "Nothing was sent. Send again to attach it once more, or send the text alone.";

test.describe("on a small phone, with the keyboard over all but five rows of the terminal", () => {
  test.use({ viewport: { width: 375, height: 667 }, hasTouch: true });
  test.skip(({ isMobile }) => !isMobile, "runs in the phone project only");

  testOnKeptSession(
    "Send closes the keyboard and an image and its message are sent",
    async ({ page, keptSession: { sid }, terminal }) => {
      const keyboard = await PhoneKeyboard.of(page);
      await takeImages(page, () => ({ json: { path: "/images/cover-1.png" } }));
      await openControl(page, terminal, sid);
      const text = page.locator(
        '.message-box[data-place="control"] .message-text',
      );
      await text.tap();
      await keyboard.leaves({ height: 300, top: 0 });
      await addPending(page, ["red.png"]);
      await runUntil(
        page,
        "the terminal has five rows",
        async () => (await terminalRows(page)).length === 5,
      );
      const clear = "\x1b[2J\x1b[H";
      const rule = "\u2500".repeat(
        terminal.frames("fit").at(-1)!.cols as number,
      );
      /* So low, the program shows the upper line of the prompt box and nothing below it. */
      terminal.send(`\x1b[?2004h${clear}Ready\x1b[5;1H${rule}\x1b[5;3H`);
      await terminalShows(page, rule);

      await page
        .locator('.message-box[data-place="control"] .message-send')
        .tap();
      /* A phone closes its keyboard when the text field loses the focus. */
      await runUntil(page, "the text field loses the focus", () =>
        text.evaluate((field) => field !== document.activeElement),
      );
      expect(terminal.typed()).toBe("");
      await keyboard.closes();
      await runUntil(
        page,
        "the terminal has its full height",
        async () => (await terminalRows(page)).length > 20,
      );
      terminal.send(`${clear}Ready\r\n${rule}\r\n\u276f \r\n${rule}\x1b[3;3H`);
      await runUntil(page, "the image is put into the prompt", () =>
        terminal.typed().includes(pasted("/images/cover-1.png")),
      );
      await expect(text).toHaveValue(TEXT);

      terminal.send("[Image #1] ");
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
          { type: "message", text: TEXT },
          { type: "releasePrompt" },
        ]);
      await expect(page.locator(".pending-image")).toHaveCount(0);
      await expect(text).toHaveValue("");
    },
  );
});

const TOUCH_SCREENS = [
  /* `typed` is the key typed while the label is awaited, "" for none. */
  { device: "a phone", viewport: { width: 390, height: 844 }, typed: "x" },
  { device: "a tablet", viewport: { width: 820, height: 1180 }, typed: "" },
];

for (const { device, viewport, typed } of TOUCH_SCREENS) {
  test.describe(`on the touch screen of ${device}`, () => {
    test.use({ viewport, hasTouch: true });
    /* The sizes are set here, so one project is enough. */
    test.skip(({ isMobile }) => !isMobile, "runs in the phone project only");

    testOnKeptSession(
      "an image and its message are sent through a window that shrinks and grows again",
      async ({ page, keptSession: { sid }, terminal }) => {
        await sendOneImage(page, terminal, sid);
        await expectStatus(page, "Waiting for the session\u2026");

        terminal.takesSize = false;
        const asked = terminal.frames("fit").length;
        await resizeWindow(page, -300);
        await runUntil(
          page,
          "the page asks for the lower window's size",
          () => terminal.frames("fit").length > asked,
        );
        const lower = terminal.frames("fit").at(-1)!;
        await resizeWindow(page, 300);
        await page.clock.runFor(SETTLED_MS);

        terminal.takesSize = true;
        terminal.tell({ type: "size", cols: lower.cols, rows: lower.rows });
        await runUntil(
          page,
          "the terminal has the window's size again",
          async () => {
            const { rows } = terminal.frames("fit").at(-1)!;
            return (
              (rows as number) > (lower.rows as number) &&
              (await terminalRows(page)).length === rows
            );
          },
        );
        await page.clock.runFor(SETTLED_MS);
        await expectStatus(page, "Waiting for the session\u2026");
        await expect(
          page.locator('.message-box[data-place="control"] .message-send'),
        ).toBeDisabled();

        terminal.send("[Image #1] ");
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
            { type: "message", text: TEXT },
            { type: "releasePrompt" },
          ]);
        await expect(page.locator(".pending-image")).toHaveCount(0);
        await expect(
          page.locator('.message-box[data-place="control"] .message-text'),
        ).toHaveValue("");
        await expect(page.locator(".image-status-text")).toHaveText("");
      },
    );

    testOnKeptSession(
      "an image and its message are sent while a page at a desk that had the size is resized",
      async ({ openPage, keptSession: { sid } }) => {
        const session = new SharedSession(PROMPT);
        const page = await openPage({ viewport, hasTouch: true });
        await takeImages(page, (count) => ({
          json: { path: `/images/cover-${count}.png` },
        }));
        const sender = await session.open(page, sid);
        const desk = await session.open(
          await openPage({ viewport: { width: 1400, height: 900 } }),
          sid,
        );
        await addPending(page, ["red.png"]);

        session.holdRequests();
        const [before, deskBefore] = [sender, desk].map(
          (one) => one.requests().length,
        );
        await resizeWindow(desk.page, -200);
        await page
          .locator('.message-box[data-place="control"] .message-send')
          .click();
        await session.until(
          "both pages ask for a size",
          () =>
            sender.requests().length > before &&
            desk.requests().length > deskBefore,
        );
        expect(sender.typed()).toBe("");
        session.readRequests([desk, sender]);
        await session.until("the image is put into the prompt", () =>
          sender.typed().includes(pasted("/images/cover-1.png")),
        );

        await resizeWindow(desk.page, 200);
        await session.pass(SETTLED_MS);
        await expectStatus(page, "Waiting for the session\u2026");
        session.print("[Image #1] ");
        await session.until("the message is sent", () =>
          sent(sender).some(
            (one) => typeof one !== "string" && one.type === "message",
          ),
        );

        await expect
          .poll(() => sent(sender))
          .toEqual([
            { type: "holdPrompt" },
            pasted("/images/cover-1.png"),
            { type: "message", text: TEXT },
            { type: "releasePrompt" },
          ]);
        expect(desk.typed()).toBe("");
        await expect(page.locator(".pending-image")).toHaveCount(0);
        await expect(
          page.locator('.message-box[data-place="control"] .message-text'),
        ).toHaveValue("");
        await expect(page.locator(".image-status-text")).toHaveText("");
      },
    );

    testOnKeptSession(
      "an upload that is not answered is cancelled at its limit, and nothing is lost",
      async ({ page, keptSession: { sid }, terminal }) => {
        const held: Route[] = [];
        await page.route("**/api/sessions/*/images", (route) => {
          held.push(route);
        });
        const cancelledUploads: string[] = [];
        /* The page's own reads can be cancelled too: the passed time covers the 10 s limit of a read
           of the board before the answer, which takes real time, has arrived, and with the host then
           not reached the reads beside it are given up. */
        page.on("requestfailed", (request) => {
          const { pathname } = new URL(request.url());
          if (pathname.endsWith("/images")) cancelledUploads.push(pathname);
        });
        terminal.screen = PROMPT;
        await openControl(page, terminal, sid);
        await addPending(page, ["red.png"]);

        await page
          .locator('.message-box[data-place="control"] .message-send')
          .click();
        await runUntil(page, "the image is uploaded", () => held.length === 1);
        await expectStatus(page, "Uploading image 1 of 1\u2026");

        await passTime(page, terminal, 85_000);
        await expectStatus(page, "Uploading image 1 of 1\u2026");
        expect(cancelledUploads).toEqual([]);

        await passTime(page, terminal, 8000);
        await expectStatus(
          page,
          "The image could not be uploaded within 90 seconds. The connection may be too slow. " +
            "Nothing was sent; your message and images are kept.",
        );
        await expect.poll(() => cancelledUploads).toHaveLength(1);
        await expect(page.locator(".pending-image")).toHaveAttribute(
          "data-state",
          "failed",
        );
        await expect(
          page.locator('.message-box[data-place="control"] .message-text'),
        ).toHaveValue(TEXT);
        await expect(
          page.locator('.message-box[data-place="control"] .message-send'),
        ).toBeEnabled();

        await held[0].fulfill({ json: { path: "/images/late.png" } });
        await page.clock.runFor(SETTLED_MS);
        expect(terminal.typed()).toBe("");
        expect(terminal.frames("message")).toEqual([]);
      },
    );

    testOnKeptSession(
      "after an image that is not confirmed, Send warns and the text can go alone",
      async ({ page, keptSession: { sid }, terminal }) => {
        const given = await sendWithoutAnAnswer(page, terminal, sid, typed);
        if (device === "a phone") {
          await useWideFont(page);
          expect(await statusLines(page, LOOK)).toBeLessThanOrEqual(2);
        }

        await page
          .locator('.message-box[data-place="control"] .message-send')
          .click();
        await expectStatus(page, WARNING);
        await page.clock.runFor(SETTLED_MS);
        expect(terminal.frames("message")).toEqual([]);
        expect(given).toHaveLength(1);

        await page.getByRole("button", { name: "Send the text alone" }).click();
        await expect
          .poll(() => terminal.frames("message"))
          .toEqual([{ type: "message", text: TEXT }]);
        await expect(
          page.locator('.message-box[data-place="control"] .message-text'),
        ).toHaveValue("");
        await expect(page.locator(".pending-image .pending-name")).toHaveText([
          "red.png",
        ]);
        await page.clock.runFor(SETTLED_MS);
        expect(terminal.typed()).toBe(pasted("/images/cover-1.png") + typed);
        expect(given).toHaveLength(1);
      },
    );

    testOnKeptSession(
      "after an image that is not confirmed, a second Send attaches it once more",
      async ({ page, keptSession: { sid }, terminal }) => {
        const given = await sendWithoutAnAnswer(page, terminal, sid, typed);

        await page
          .locator('.message-box[data-place="control"] .message-send')
          .click();
        await expectStatus(page, WARNING);
        await page
          .locator('.message-box[data-place="control"] .message-send')
          .click();
        await runUntil(page, "the image is put into the prompt again", () =>
          terminal.typed().includes(pasted("/images/cover-2.png")),
        );
        expect(given).toHaveLength(2);

        terminal.send("[Image #2] ");
        await runUntil(
          page,
          "the message is sent",
          () => terminal.frames("message").length > 0,
        );
        expect(terminal.frames("message")).toEqual([
          { type: "message", text: TEXT },
        ]);
        await expect(page.locator(".pending-image")).toHaveCount(0);
      },
    );
  });
}
