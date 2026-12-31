import type { Page, TestInfo } from "@playwright/test";

import pairingCode from "../fixtures/payloads/pairing-code";
import { openControl, terminalShows } from "./control-view";
import { answerAddresses, openSettings, settingsSheet } from "./settings";
import { expect, test, testOnKeptSession } from "./support/test";

/* A code made as the board's owner makes one, over the board's own command line. */
async function newCode(board: {
  cli: (...args: string[]) => Promise<string>;
}): Promise<string> {
  const code = /^pairing code: (\S+)$/m.exec(await board.cli("pair"))?.[1];
  if (!code) throw new Error("the board made no pairing code");
  return code;
}

/* The workers' boards keep their devices from one test to the next. */
const deviceName = ({ testId, retry }: TestInfo) =>
  `Test device ${testId.slice(-8)}-${retry}`;

const pairingSheet = (page: Page) =>
  page.getByRole("dialog", { name: "Pair this browser", exact: true });

const pairRow = (page: Page) =>
  settingsSheet(page).getByRole("button", { name: /^Pair this browser/ });

async function pairOnScreen(page: Page, name: string): Promise<void> {
  const sheet = pairingSheet(page);
  await sheet.getByLabel("Name of this device").fill(name);
  await sheet.getByRole("button", { name: "Pair", exact: true }).click();
  await expect(sheet).toContainText(`This browser is paired as ${name}.`);
}

test(
  "a browser is paired from the settings by a code, after a refusal",
  { tag: "@any-size" },
  async ({ page, board, isMobile }, testInfo) => {
    const name = deviceName(testInfo);
    await page.goto("/");
    await expect(pairingSheet(page)).toBeHidden();
    await openSettings(page, isMobile);
    await pairRow(page).click();
    const sheet = pairingSheet(page);
    const code = sheet.getByLabel("Code or pairing link");

    await code.fill("not-a-code");
    await sheet.getByRole("button", { name: "Pair", exact: true }).click();
    await expect(sheet.getByRole("alert")).not.toBeEmpty();

    await code.fill(await newCode(board));
    await pairOnScreen(page, name);

    await page.keyboard.press("Escape");
    await expect(sheet).toBeHidden();
    await openSettings(page, isMobile);
    await expect(settingsSheet(page)).toContainText(`Paired as ${name}`);
    await expect(pairRow(page)).toHaveCount(0);
  },
);

test(
  "a pairing link pairs with one press and leaves no code behind",
  { tag: "@any-size" },
  async ({ page, board }, testInfo) => {
    const code = await newCode(board);
    await page.goto(`/#pair=${code}`);

    await expect(
      pairingSheet(page).getByLabel("Code or pairing link"),
    ).toHaveValue(code);
    await expect(
      pairingSheet(page).getByLabel("Name of this device"),
    ).not.toHaveValue("");
    expect(page.url()).not.toContain(code);
    await pairOnScreen(page, deviceName(testInfo));

    await page.goBack();
    expect(page.url()).not.toContain(code);
  },
);

test(
  "a pairing link given to the open page opens the pairing screen",
  { tag: "@any-size" },
  async ({ page }) => {
    await page.goto("/");
    await expect(page.locator(".wrap")).toBeVisible();
    await page.evaluate(() => {
      location.hash = "#pair=MADE-UP1";
    });

    await expect(
      pairingSheet(page).getByLabel("Code or pairing link"),
    ).toHaveValue("MADE-UP1");
    expect(page.url()).not.toContain("MADE-UP1");
  },
);

test(
  "a revoked browser says that it is no longer paired",
  { tag: "@any-size" },
  async ({ page, board, isMobile }, testInfo) => {
    const name = deviceName(testInfo);
    await page.goto(`/#pair=${await newCode(board)}`);
    await pairOnScreen(page, name);
    await page.keyboard.press("Escape");

    await board.cli("devices", "revoke", name);
    await openSettings(page, isMobile);

    await expect(pairRow(page)).toContainText(
      "This browser is no longer paired.",
    );
  },
);

test("a paired browser makes a pairing QR code by a press", async ({
  page,
  board,
  isMobile,
}, testInfo) => {
  test.skip(isMobile, "a touch screen offers no phone link");
  let asked = 0;
  let withHttpsAddress = true;
  await page.route(/\/api\/pairing-codes$/, (route) => {
    asked++;
    const { qrCode, ...without } = pairingCode;
    const svg =
      '<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10"/>';
    return route.fulfill({
      json: withHttpsAddress ? { ...without, qrCode: svg } : without,
    });
  });
  await answerAddresses(page);
  await page.route(/\/made-up-code$/, (route) =>
    route.fulfill({
      contentType: "image/svg+xml",
      body: pairingCode.qrCode,
    }),
  );
  await page.goto(`/#pair=${await newCode(board)}`);
  await pairOnScreen(page, deviceName(testInfo));
  await page.keyboard.press("Escape");

  await openSettings(page, isMobile);
  const sheet = settingsSheet(page);
  await sheet.getByRole("button", { name: "Open on phone" }).click();
  const panel = sheet.locator("#phone-panel");
  await expect(panel.getByRole("img", { name: /^QR code of/ })).toHaveAttribute(
    "src",
    /^blob:/,
  );
  expect(asked, "opening the panel makes no code").toBe(0);

  const make = panel.getByRole("button", { name: "Make a pairing code" });
  await make.click();
  const code = panel.getByRole("img", { name: "Pairing QR code" });
  await expect(code).toHaveAttribute("src", /^blob:/);
  await expect(code).toHaveJSProperty("naturalWidth", 10);
  await expect(panel).toContainText("10 minutes");

  withHttpsAddress = false;
  await make.click();
  await expect(panel).toContainText("AGENT_BOARD_HTTPS_ADDRESS");
  await expect(code).toHaveCount(0);
});

testOnKeptSession(
  "the page's headers stop neither the service worker, the manifest nor a terminal",
  { tag: "@any-size" },
  async ({ page, context, keptSession: { sid }, terminal }) => {
    const violations: string[] = [];
    context.on("console", (message) => {
      if (message.text().includes("Content Security Policy"))
        violations.push(message.text());
    });
    const [response] = await Promise.all([
      page.waitForResponse((answer) => answer.request().isNavigationRequest()),
      openControl(page, terminal, sid),
    ]);
    expect(response.headers()["content-security-policy"]).toContain(
      "default-src 'self'",
    );

    terminal.send("Shelved");
    await terminalShows(page, "Shelved");
    const loaded = await page.evaluate(async () => {
      await navigator.serviceWorker.register("service-worker.js");
      await navigator.serviceWorker.ready;
      const link = document.querySelector<HTMLLinkElement>(
        'link[rel="manifest"]',
      )!;
      return (await fetch(link.href)).ok;
    });

    expect(loaded).toBe(true);
    expect(violations).toEqual([]);
  },
);
