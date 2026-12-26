import type { Page } from "@playwright/test";

import { expect, test } from "./support/test";

/* The control is the same at every size, so most cases run at the desk alone. */
const ANY_SIZE = "the size of the window does not matter here";

/* Base64url, as the host names its key. */
const PUBLIC_KEY = "BAECAwQF";
const PUBLIC_KEY_BYTES = [4, 1, 2, 3, 4, 5];

const ENDPOINT = "https://push.example.org/made-up-device";
const KEYS = { p256dh: "made-up-p256dh", auth: "made-up-auth" };

type Switches = { needsYou: boolean; turnEnded: boolean };
type HostAnswer = Record<string, unknown>;

const HOST_WITH_PUSH = {
  on: true,
  maySubscribe: true,
  publicKey: PUBLIC_KEY,
};

/**
 * Answers for the host's `api/push`: `host` is what it says of itself, and a subscription sent to
 * it is held until it is forgotten. Gives what was posted, in order.
 */
async function standInHost(page: Page, host: () => HostAnswer) {
  const posted: [string, unknown][] = [];
  let held: Switches | null = null;

  await page.route(/\/api\/push(?:\/|$)/, async (route) => {
    const request = route.request();
    const path = new URL(request.url()).pathname.replace("/api/push", "");
    if (request.method() === "GET") return route.fulfill({ json: host() });

    const body = request.postDataJSON();
    posted.push([path, body]);
    if (path === "/subscriptions") {
      held = { needsYou: body.needsYou, turnEnded: body.turnEnded };
      return route.fulfill({ json: { id: "made-up-id" } });
    }
    if (path === "/subscriptions/check") {
      if (!held) return route.fulfill({ json: { held: false } });
      if ("needsYou" in body)
        held = { needsYou: body.needsYou, turnEnded: body.turnEnded };
      return route.fulfill({
        json: { held: true, id: "made-up-id", ...held },
      });
    }
    held = null;
    return route.fulfill({ json: {} });
  });

  /** What was posted since the last call. */
  return () => posted.splice(0);
}

/**
 * Stands for the browser's push service, which no test may reach: the subscription lives in the
 * tab's session storage and so outlasts a reload.
 */
async function standInPushService(page: Page): Promise<void> {
  await page.addInitScript(
    ({ endpoint, keys }) => {
      const KEY = "test.push-subscription";
      const held = () => {
        const stored = sessionStorage.getItem(KEY);
        if (!stored) return null;
        return {
          endpoint,
          options: {
            applicationServerKey: new Uint8Array(JSON.parse(stored)).buffer,
          },
          toJSON: () => ({ endpoint, keys }),
          unsubscribe: async () => {
            sessionStorage.removeItem(KEY);
            return true;
          },
        };
      };
      Object.assign(PushManager.prototype, {
        getSubscription: async () => held(),
        subscribe: async (options: { applicationServerKey: Uint8Array }) => {
          sessionStorage.setItem(
            KEY,
            JSON.stringify([...options.applicationServerKey]),
          );
          return held();
        },
      });
    },
    { endpoint: ENDPOINT, keys: KEYS },
  );
}

/** A browser that has not been asked about notifications yet and allows them when it is. */
async function standInPermission(page: Page): Promise<void> {
  await page.addInitScript(() => {
    const KEY = "test.notifications-allowed";
    Object.defineProperty(Notification, "permission", {
      get: () => (sessionStorage.getItem(KEY) ? "granted" : "default"),
    });
    Notification.requestPermission = async () => {
      sessionStorage.setItem(KEY, "asked");
      return "granted";
    };
  });
}

const control = (page: Page) => page.locator("#notify");
const lines = (page: Page) => page.locator("#notify > div > span");
const buttons = (page: Page) => page.locator("#notify button");
const button = (page: Page, name: string) =>
  control(page).getByRole("button", { name, exact: true });

const boardRequest = (page: Page, query: string) =>
  page.waitForRequest((request) => {
    const url = new URL(request.url());
    return url.pathname === "/api/board" && url.search === query;
  });

test("the switches subscribe this browser, keep the subscription over a reload and end it", async ({
  page,
  isMobile,
}) => {
  test.skip(isMobile, ANY_SIZE);
  await standInPermission(page);
  await standInPushService(page);
  const posted = await standInHost(page, () => HOST_WITH_PUSH);
  await page.goto("/");

  await expect(lines(page)).toHaveText([
    "Browser notifications are off.",
    "When a turn ends: off.",
  ]);
  await expect(buttons(page)).toHaveText(["Turn on", "Turn on"]);

  await button(page, "Turn on browser notifications").click();

  await expect(lines(page)).toHaveText([
    "Browser notifications are on.",
    "When a turn ends: off.",
  ]);
  await expect(button(page, "Turn off browser notifications")).toBeEnabled();
  const first = { needsYou: true, turnEnded: false };
  expect(posted()).toEqual([
    ["/subscriptions/check", { endpoint: ENDPOINT, ...first }],
    ["/subscriptions", { endpoint: ENDPOINT, keys: KEYS, ...first }],
  ]);
  expect(
    await page.evaluate(() =>
      JSON.parse(sessionStorage.getItem("test.push-subscription")!),
    ),
    "the subscription is made with the host's key",
  ).toEqual(PUBLIC_KEY_BYTES);

  await button(page, "Turn on notifications when a turn ends").click();

  await expect(lines(page)).toHaveText([
    "Browser notifications are on.",
    "When a turn ends: on.",
  ]);
  await expect(buttons(page)).toHaveText(["Turn off", "Turn off"]);
  await expect(
    button(page, "Turn off notifications when a turn ends"),
  ).toBeEnabled();
  expect(posted()).toEqual([
    [
      "/subscriptions/check",
      { endpoint: ENDPOINT, needsYou: true, turnEnded: true },
    ],
  ]);

  const seen = boardRequest(page, "?visibleTo=made-up-id");
  await page.reload();
  await seen;

  await expect(lines(page)).toHaveText([
    "Browser notifications are on.",
    "When a turn ends: on.",
  ]);
  await expect
    .poll(posted, { message: "the opening compares, and sends nothing again" })
    .toEqual([["/subscriptions/check", { endpoint: ENDPOINT }]]);

  await button(page, "Turn off browser notifications").click();

  await expect(button(page, "Turn on browser notifications")).toBeEnabled();
  expect(posted()).toEqual([
    [
      "/subscriptions/check",
      { endpoint: ENDPOINT, needsYou: false, turnEnded: true },
    ],
  ]);

  const unseen = boardRequest(page, "");
  await button(page, "Turn off notifications when a turn ends").click();

  await expect(
    button(page, "Turn on notifications when a turn ends"),
  ).toBeEnabled();
  await expect(lines(page)).toHaveText([
    "Browser notifications are off.",
    "When a turn ends: off.",
  ]);
  expect(posted()).toEqual([["/subscriptions/forget", { endpoint: ENDPOINT }]]);
  await unseen;
});

test("without a host that takes a subscription the switches work and nothing is sent", async ({
  page,
  isMobile,
}) => {
  test.skip(isMobile, ANY_SIZE);
  await standInPermission(page);
  await standInPushService(page);
  let host: HostAnswer = {
    on: false,
    reason: "it is set to off",
    maySubscribe: false,
    reasonNot: "push notifications are off",
  };
  const posted = await standInHost(page, () => host);
  await page.goto("/");

  const pushOff = control(page).getByText(
    "Push notifications are off on the board's computer " +
      "(AGENT_BOARD_PUSH_NOTIFICATIONS): it is set to off.",
    { exact: true },
  );
  await expect(pushOff).toBeVisible();
  await button(page, "Turn on browser notifications").click();
  await expect(lines(page)).toHaveText([
    "Browser notifications are on.",
    "When a turn ends: off.",
  ]);
  await expect(pushOff).toBeVisible();

  host = {
    on: true,
    publicKey: PUBLIC_KEY,
    maySubscribe: false,
    reasonNot: "this address may not subscribe",
  };
  const answered = page.waitForResponse(/\/api\/push$/);
  await page.reload();
  await (await answered).finished();
  await button(page, "Turn on notifications when a turn ends").click();

  await expect(lines(page)).toHaveText([
    "Browser notifications are on.",
    "When a turn ends: on.",
  ]);
  await expect(
    button(page, "Turn off notifications when a turn ends"),
  ).toBeEnabled();
  /* Only the two switches: the caller is told of no reason. */
  await expect(control(page).locator("> div")).toHaveCount(2);
  expect(posted()).toEqual([]);
});

test("an iPhone's Safari tab is told to add the board to the Home Screen", async ({
  page,
  isMobile,
}) => {
  test.skip(!isMobile, "only a phone has a Home Screen to add the board to");
  await page.addInitScript(() => {
    Reflect.deleteProperty(window, "Notification");
    Object.defineProperty(navigator, "standalone", { value: false });
  });
  await page.goto("/");

  await expect(control(page)).toHaveText(
    "Add to Home Screen, then open the board from there.",
  );
  await expect(control(page)).toBeVisible();
  await expect(buttons(page)).toHaveCount(0);
});

test("a tap on a notification opens the session and view it names", async ({
  page,
  context,
  sessions,
  isMobile,
}) => {
  test.skip(!isMobile, "a tap on a notification is at home on a phone");
  await standInPushService(page);
  await standInHost(page, () => HOST_WITH_PUSH);
  const [first, second] = await sessions.addAll([{}, {}]);
  await page.goto(`/#${first.sid}`);
  await expect(page.locator("#bar-name")).toHaveText(first.title);
  await page.evaluate(async () => {
    await navigator.serviceWorker.ready;
  });
  const [worker] = context.serviceWorkers();
  /* What the worker does with a tapped notification, which no test can show. */
  const tap = (data: { sid: string; view: string }) =>
    worker.evaluate(
      (data) =>
        (
          globalThis as unknown as {
            openBoard: (data: unknown) => Promise<void>;
          }
        ).openBoard(data),
      data,
    );

  await tap({ sid: second.sid, view: "control" });

  await expect(page).toHaveURL(new RegExp(`#${second.sid}/control$`));
  await expect(page.locator("#bar-name")).toHaveText(second.title);
  await expect(page.locator("#message-box")).toBeVisible();

  await tap({ sid: first.sid, view: "decisions" });

  await expect(page).toHaveURL(new RegExp(`#${first.sid}$`));
  await expect(page.locator("#bar-name")).toHaveText(first.title);
  await expect(page.locator("#message-box")).toBeHidden();
});
