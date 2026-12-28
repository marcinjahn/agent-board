import type { Page } from "@playwright/test";

import { itemRows, rowOf, shelves, storedValue } from "./overview";
import { openSettings, settingsSheet } from "./settings";
import { standInPermission } from "./support/notification-permission";
import { expect, test } from "./support/test";

/* Base64url, as the host names its key. */
const PUBLIC_KEY = "BAECAwQF";
const PUBLIC_KEY_BYTES = [4, 1, 2, 3, 4, 5];

const ENDPOINT = "https://push.example.org/made-up-device";
const KEYS = { p256dh: "made-up-p256dh", auth: "made-up-auth" };

const SUBSCRIPTION_KEY = "test.push-subscription";
const BROWSER_FAILS_KEY = "test.push-service-fails";
const DEVICE_KEY = "agent-board.push-device";

const FAILURE = "This device is notified only while the board is open here: ";

type Switches = { needsYou: boolean; turnEnded: boolean; reports: boolean };
type HostAnswer = Record<string, unknown>;

const HOST_WITH_PUSH = {
  on: true,
  maySubscribe: true,
  publicKey: PUBLIC_KEY,
};

const switchesOf = ({ needsYou, turnEnded, reports }: Switches): Switches => ({
  needsYou,
  turnEnded,
  reports,
});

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
      held = switchesOf(body);
      return route.fulfill({ json: { id: "made-up-id" } });
    }
    if (path === "/subscriptions/check") {
      if (!held) return route.fulfill({ json: { held: false } });
      if ("needsYou" in body) held = switchesOf(body);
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
 * tab's session storage and so outlasts a reload. `unsubscribe()` waits for `beforeUnsubscribe`.
 */
async function standInPushService(
  page: Page,
  beforeUnsubscribe?: () => Promise<void>,
): Promise<void> {
  if (beforeUnsubscribe)
    await page.exposeFunction("beforeUnsubscribe", beforeUnsubscribe);
  await page.addInitScript(
    ({ endpoint, keys, KEY }) => {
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
            await (
              window as { beforeUnsubscribe?: () => Promise<void> }
            ).beforeUnsubscribe?.();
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
    { endpoint: ENDPOINT, keys: KEYS, KEY: SUBSCRIPTION_KEY },
  );
}

/**
 * Lets a test make the push service of `standInPushService` refuse to subscribe, by storing
 * BROWSER_FAILS_KEY in the tab's session storage.
 */
async function standInFailingPushService(page: Page): Promise<void> {
  await page.addInitScript((key) => {
    const { subscribe } = PushManager.prototype;
    PushManager.prototype.subscribe = function (options) {
      if (sessionStorage.getItem(key))
        return Promise.reject(new Error("the push service does not answer"));
      return subscribe.call(this, options);
    };
  }, BROWSER_FAILS_KEY);
}

const control = (page: Page) => page.locator("#notify");
const lines = (page: Page) => page.locator("#notify > div > span");
const buttons = (page: Page) => page.locator("#notify button");
const button = (page: Page, name: string) =>
  control(page).getByRole("button", { name, exact: true });

const failureLine = (page: Page) => control(page).getByText(FAILURE);
/* What the page says without the settings open. */
const warnings = (page: Page) => page.locator("#board-warnings");
const disabledButtons = (page: Page) =>
  page.locator('#notify button[aria-disabled="true"]');

const heldSubscription = (page: Page) =>
  page.evaluate((key) => sessionStorage.getItem(key), SUBSCRIPTION_KEY);

async function subscribeByTap(page: Page): Promise<void> {
  await button(page, "Turn on browser notifications").click();
  await expect(button(page, "Turn off browser notifications")).toBeEnabled();
}

/**
 * Leaves a subscribed device with a failure line: at an opening the browser has lost its
 * subscription and fails to make a new one, which the page survives with the device's id. The line
 * is then said with the settings closed. For the desk.
 */
async function failAtOpening(page: Page): Promise<void> {
  await openSettings(page, false);
  await subscribeByTap(page);
  await page.evaluate(
    ([subscription, fails]) => {
      sessionStorage.removeItem(subscription);
      sessionStorage.setItem(fails, "yes");
    },
    [SUBSCRIPTION_KEY, BROWSER_FAILS_KEY],
  );
  await page.reload();
  await expect(warnings(page)).toContainText(
    FAILURE + "the browser could not subscribe.",
  );
  await expect(settingsSheet(page)).toBeHidden();
  expect(await storedValue(page, DEVICE_KEY)).toBe("made-up-id");
}

/** The browser has a subscription again, as when another tab of the board has made one. */
async function restoreSubscription(page: Page): Promise<void> {
  await page.evaluate(
    ([subscription, value, fails]) => {
      sessionStorage.setItem(subscription, value);
      sessionStorage.removeItem(fails);
    },
    [SUBSCRIPTION_KEY, JSON.stringify(PUBLIC_KEY_BYTES), BROWSER_FAILS_KEY],
  );
}

/** Hides the page and shows it again, as a change of tabs does. */
async function showAgain(page: Page): Promise<void> {
  await page.evaluate(() => {
    for (const hidden of [true, false]) {
      Object.defineProperties(document, {
        hidden: { configurable: true, get: () => hidden },
        visibilityState: {
          configurable: true,
          get: () => (hidden ? "hidden" : "visible"),
        },
      });
      document.dispatchEvent(new Event("visibilitychange"));
    }
  });
}

const boardRequest = (page: Page, query: string) =>
  page.waitForRequest((request) => {
    const url = new URL(request.url());
    return url.pathname === "/api/board" && url.search === query;
  });

test(
  "the switches subscribe this browser, keep the subscription over a reload and end it",
  { tag: "@any-size" },
  async ({ page }) => {
    await standInPermission(page);
    await standInPushService(page);
    const posted = await standInHost(page, () => HOST_WITH_PUSH);
    await page.goto("/");
    await openSettings(page, false);

    await expect(lines(page)).toHaveText([
      "Browser notifications are off.",
      "When a turn ends: off.",
      "Reports to read: off.",
    ]);
    await expect(buttons(page)).toHaveText(["Turn on", "Turn on", "Turn on"]);

    await button(page, "Turn on browser notifications").click();

    await expect(lines(page)).toHaveText([
      "Browser notifications are on.",
      "When a turn ends: off.",
      "Reports to read: on.",
    ]);
    await expect(button(page, "Turn off browser notifications")).toBeEnabled();
    const first = { needsYou: true, turnEnded: false, reports: true };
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
      "Reports to read: on.",
    ]);
    await expect(buttons(page)).toHaveText([
      "Turn off",
      "Turn off",
      "Turn off",
    ]);
    await expect(
      button(page, "Turn off notifications when a turn ends"),
    ).toBeEnabled();
    const all = { needsYou: true, turnEnded: true, reports: true };
    expect(posted()).toEqual([
      ["/subscriptions/check", { endpoint: ENDPOINT, ...all }],
    ]);

    await button(page, "Turn off notifications of reports to read").click();

    await expect(
      button(page, "Turn on notifications of reports to read"),
    ).toBeEnabled();
    expect(posted()).toEqual([
      ["/subscriptions/check", { endpoint: ENDPOINT, ...all, reports: false }],
    ]);

    const seen = boardRequest(page, "?visibleTo=made-up-id");
    await page.reload();
    await seen;
    await openSettings(page, false);

    await expect(lines(page)).toHaveText([
      "Browser notifications are on.",
      "When a turn ends: on.",
      "Reports to read: off.",
    ]);
    await expect
      .poll(posted, {
        message: "the opening compares, and sends nothing again",
      })
      .toEqual([["/subscriptions/check", { endpoint: ENDPOINT }]]);

    await button(page, "Turn on notifications of reports to read").click();

    await expect(
      button(page, "Turn off notifications of reports to read"),
    ).toBeEnabled();
    expect(posted()).toEqual([
      ["/subscriptions/check", { endpoint: ENDPOINT, ...all }],
    ]);

    await button(page, "Turn off browser notifications").click();

    await expect(button(page, "Turn on browser notifications")).toBeEnabled();
    expect(posted()).toEqual([
      ["/subscriptions/check", { endpoint: ENDPOINT, ...all, needsYou: false }],
    ]);

    await button(page, "Turn off notifications when a turn ends").click();

    await expect(
      button(page, "Turn on notifications when a turn ends"),
    ).toBeEnabled();
    expect(posted()).toEqual([
      [
        "/subscriptions/check",
        {
          endpoint: ENDPOINT,
          needsYou: false,
          turnEnded: false,
          reports: true,
        },
      ],
    ]);

    const unseen = boardRequest(page, "");
    await button(page, "Turn off notifications of reports to read").click();

    await expect(
      button(page, "Turn on notifications of reports to read"),
    ).toBeEnabled();
    await expect(lines(page)).toHaveText([
      "Browser notifications are off.",
      "When a turn ends: off.",
      "Reports to read: off.",
    ]);
    expect(posted()).toEqual([
      ["/subscriptions/forget", { endpoint: ENDPOINT }],
    ]);
    await unseen;
  },
);

test(
  "without a host that takes a subscription the switches work and nothing is sent",
  { tag: "@any-size" },
  async ({ page }) => {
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
    await openSettings(page, false);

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
      "Reports to read: on.",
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
    await openSettings(page, false);
    await button(page, "Turn on notifications when a turn ends").click();

    await expect(lines(page)).toHaveText([
      "Browser notifications are on.",
      "When a turn ends: on.",
      "Reports to read: on.",
    ]);
    await expect(
      button(page, "Turn off notifications when a turn ends"),
    ).toBeEnabled();
    /* Only the three switches: the caller is told of no reason. */
    await expect(control(page).locator("> div")).toHaveCount(3);
    expect(posted()).toEqual([]);
  },
);

test(
  "a refused subscription is said when the buttons are enabled again",
  { tag: "@any-size" },
  async ({ page }) => {
    let unsubscribing = false;
    let letUnsubscribe = () => {};
    const allowed = new Promise<void>((resolve) => (letUnsubscribe = resolve));
    await standInPermission(page);
    await standInPushService(page, () => {
      unsubscribing = true;
      return allowed;
    });
    await standInHost(page, () => HOST_WITH_PUSH);
    await page.route(/\/api\/push\/subscriptions$/, (route) =>
      route.fulfill({
        status: 403,
        json: { error: "there are too many devices" },
      }),
    );
    await page.goto("/");
    await openSettings(page, false);
    await expect(buttons(page)).toHaveText(["Turn on", "Turn on", "Turn on"]);
    await control(page).evaluate((notify, failure) => {
      const steps: { failure: boolean; enabled: boolean }[] = [];
      Object.assign(window, { notifySteps: steps });
      new MutationObserver(() =>
        steps.push({
          failure: notify.textContent!.includes(failure),
          enabled: Array.from(notify.querySelectorAll("button")).every(
            (button) => button.getAttribute("aria-disabled") !== "true",
          ),
        }),
      ).observe(notify, {
        subtree: true,
        childList: true,
        attributes: true,
        characterData: true,
      });
    }, FAILURE);

    await button(page, "Turn on browser notifications").click();

    await expect.poll(() => unsubscribing).toBe(true);
    await expect(disabledButtons(page)).toHaveCount(3);
    await expect(failureLine(page)).toHaveCount(0);

    letUnsubscribe();

    await expect(failureLine(page)).toHaveText(
      FAILURE + "there are too many devices.",
    );
    await expect(warnings(page)).not.toContainText(FAILURE);
    await expect(buttons(page)).toHaveCount(3);
    await expect(disabledButtons(page)).toHaveCount(0);
    const steps = await page.evaluate(
      () =>
        (
          window as unknown as {
            notifySteps: { failure: boolean; enabled: boolean }[];
          }
        ).notifySteps,
    );
    const disabled = steps.findIndex((step) => !step.enabled);
    expect(disabled, "the disabled buttons were recorded").toBeGreaterThan(-1);
    expect(
      steps.slice(disabled).filter((step) => step.failure !== step.enabled),
      "no step has the line or the enabled buttons without the other",
    ).toEqual([]);
  },
);

test(
  "a refusal at the opening of the page ends the subscription and is said",
  { tag: "@any-size" },
  async ({ page }) => {
    await standInPermission(page);
    await standInPushService(page);
    await standInHost(page, () => HOST_WITH_PUSH);
    await page.goto("/");
    await openSettings(page, false);
    await subscribeByTap(page);
    await page.route(/\/api\/push\/subscriptions\/check$/, (route) =>
      route.fulfill({
        status: 403,
        json: { error: "this device was removed" },
      }),
    );

    await page.reload();

    await expect(warnings(page)).toContainText(
      FAILURE + "this device was removed.",
    );
    await expect(settingsSheet(page)).toBeHidden();
    await expect.poll(() => heldSubscription(page)).toBeNull();
    await expect.poll(() => storedValue(page, DEVICE_KEY)).toBeNull();

    await expect(
      warnings(page).getByText(FAILURE + "this device was removed.", {
        exact: true,
      }),
      "the text beside the button is the whole sentence",
    ).toBeVisible();
    await expect(warnings(page)).toHaveText(
      FAILURE + "this device was removed." + "Open Settings",
    );
    await warnings(page)
      .getByRole("button", { name: "Open Settings", exact: true })
      .click();

    await expect(settingsSheet(page)).toBeVisible();
    await expect(failureLine(page)).toHaveText(
      FAILURE + "this device was removed.",
    );
    await expect(buttons(page)).toHaveCount(3);
    await expect(disabledButtons(page)).toHaveCount(0);
  },
);

test(
  "the failure line goes when the next opening finds the subscription held",
  { tag: "@any-size" },
  async ({ page }) => {
    await standInPermission(page);
    await standInPushService(page);
    await standInFailingPushService(page);
    const posted = await standInHost(page, () => HOST_WITH_PUSH);
    await page.goto("/");
    await failAtOpening(page);
    await restoreSubscription(page);
    posted();

    await showAgain(page);

    await expect(warnings(page)).toBeHidden();
    expect(posted()).toEqual([
      ["/subscriptions/check", { endpoint: ENDPOINT }],
    ]);
    expect(await heldSubscription(page)).not.toBeNull();
    expect(await storedValue(page, DEVICE_KEY)).toBe("made-up-id");
  },
);

test(
  "the failure line goes when the next opening drops the subscription",
  { tag: "@any-size" },
  async ({ page }) => {
    await standInPermission(page);
    await standInPushService(page);
    await standInFailingPushService(page);
    const posted = await standInHost(page, () => HOST_WITH_PUSH);
    await page.goto("/");
    await failAtOpening(page);
    await restoreSubscription(page);
    /* Another tab switches all of them off. */
    await page.evaluate(() => {
      localStorage.removeItem("agent-board.browser-notifications");
      localStorage.removeItem("agent-board.turn-notifications");
      localStorage.setItem("agent-board.report-notifications", "off");
    });
    posted();

    await showAgain(page);

    await expect(warnings(page)).toBeHidden();
    await expect.poll(() => storedValue(page, DEVICE_KEY)).toBeNull();
    expect(await heldSubscription(page)).toBeNull();
    expect(posted()).toEqual([
      ["/subscriptions/forget", { endpoint: ENDPOINT }],
    ]);
  },
);

test("a switch keeps the focus, and no key of the page acts from it", async ({
  page,
  sessions,
  isMobile,
}) => {
  await standInPermission(page);
  await standInPushService(page);
  const posted = await standInHost(page, () => ({
    on: false,
    reason: "it is set to off",
    maySubscribe: false,
    reasonNot: "push notifications are off",
  }));
  const { sid } = await sessions.add({ items: shelves(3) });
  await page.goto(`/#${sid}`);
  const rows = itemRows(page);
  const focusedRow = itemRows(page).and(page.locator(":focus"));
  const ticks = page.locator("#main-items input[type=checkbox]");
  const expectNoneTicked = async () => {
    await expect(ticks).toHaveCount(3);
    await expect(page.locator("#main-items input:checked")).toHaveCount(0);
  };
  const first = buttons(page).first();
  await expect(rows).toHaveCount(3);
  await expect(rowOf(page, "shelf-01")).toBeVisible();
  await openSettings(page, isMobile);
  await expect(control(page)).toContainText("Push notifications are off");

  await first.focus();
  await page.keyboard.press("Space");

  await expect(lines(page)).toHaveText([
    "Browser notifications are on.",
    "When a turn ends: off.",
    "Reports to read: on.",
  ]);
  await expect(first).toBeFocused();

  await page.keyboard.press("Enter");

  await expect(lines(page)).toHaveText([
    "Browser notifications are off.",
    "When a turn ends: off.",
    "Reports to read: on.",
  ]);
  await expect(first).toBeFocused();
  if (!isMobile) await expectNoneTicked();
  await expect(focusedRow).toHaveCount(0);

  for (const key of ["j", "k", "/"]) {
    await page.keyboard.press(key);
    await expect(first, `${key} leaves the focus`).toBeFocused();
    await expect(focusedRow, `${key} moves to no row`).toHaveCount(0);
  }
  await expect(page.locator("#q:focus")).toHaveCount(0);

  /* A phone's settings lie over the sessions list, where no items are drawn. */
  if (isMobile) {
    await page.keyboard.press("Escape");
    await expect(settingsSheet(page)).toBeHidden();
    await page.locator(`#tab-${sid}`).click();
    await expectNoneTicked();
  }
  expect(posted()).toEqual([]);
});

test("a switch keeps the focus while its press is worked on, and ignores keys until then", async ({
  page,
  isMobile,
}) => {
  let subscribing = false;
  let letSubscribe = () => {};
  const allowed = new Promise<void>((resolve) => (letSubscribe = resolve));
  await standInPermission(page);
  await standInPushService(page);
  const posted = await standInHost(page, () => HOST_WITH_PUSH);
  await page.route(/\/api\/push\/subscriptions$/, async (route) => {
    subscribing = true;
    await allowed;
    await route.fallback();
  });
  await page.goto("/");
  await openSettings(page, isMobile);
  const first = buttons(page).first();
  const switchedOn = [
    "Browser notifications are on.",
    "When a turn ends: off.",
    "Reports to read: on.",
  ];

  await first.focus();
  await page.keyboard.press("Space");

  await expect.poll(() => subscribing).toBe(true);
  await expect(lines(page)).toHaveText(switchedOn);
  await expect(disabledButtons(page)).toHaveCount(3);
  await expect(first).toBeFocused();

  await page.keyboard.press("Space");
  await page.keyboard.press("Enter");

  await expect(lines(page)).toHaveText(switchedOn);
  await expect(disabledButtons(page)).toHaveCount(3);
  await expect(first).toBeFocused();

  letSubscribe();

  await expect(disabledButtons(page)).toHaveCount(0);
  await expect(lines(page)).toHaveText(switchedOn);
  await expect(first).toBeFocused();
  const on = { needsYou: true, turnEnded: false, reports: true };
  expect(posted(), "the ignored keys have sent nothing").toEqual([
    ["/subscriptions/check", { endpoint: ENDPOINT, ...on }],
    ["/subscriptions", { endpoint: ENDPOINT, keys: KEYS, ...on }],
  ]);

  await page.keyboard.press("Enter");

  await expect(lines(page)).toHaveText([
    "Browser notifications are off.",
    "When a turn ends: off.",
    "Reports to read: on.",
  ]);
  await expect(disabledButtons(page)).toHaveCount(0);
  await expect(first).toBeFocused();
  expect(posted()).toEqual([
    ["/subscriptions/check", { endpoint: ENDPOINT, ...on, needsYou: false }],
  ]);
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
  await openSettings(page, isMobile);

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
  await openSettings(page, isMobile);
  await expect(settingsSheet(page)).toBeVisible();

  await tap({ sid: second.sid, view: "control" });

  await expect(settingsSheet(page)).toBeHidden();
  await expect(page).toHaveURL(new RegExp(`#${second.sid}/control$`));
  await expect(page.locator("#bar-name")).toHaveText(second.title);
  await expect(page.locator("#message-box")).toBeVisible();

  await tap({ sid: first.sid, view: "overview" });

  await expect(page).toHaveURL(new RegExp(`#${first.sid}$`));
  await expect(page.locator("#bar-name")).toHaveText(first.title);
  await expect(page.locator("#message-box")).toBeHidden();
});
