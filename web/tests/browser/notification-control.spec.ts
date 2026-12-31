import type { Page } from "@playwright/test";

import { itemRows, poll, rowOf, shelves, storedValue } from "./overview";
import { openSettings, settingsSheet } from "./settings";
import { rectangleOf } from "./support/geometry";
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
const PRESS_FAILURE = "Could not change the notifications: ";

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

const SWITCH_NAMES = [
  "Something needs you",
  "A turn ends",
  "A report to read",
] as const;
type SwitchName = (typeof SWITCH_NAMES)[number];

const control = (page: Page) => page.locator("#notify");
const switches = (page: Page) => control(page).locator("input.switch");
const switchOf = (page: Page, name: SwitchName) =>
  control(page).getByLabel(name, { exact: true });
/* The words of a switch's row, which a finger or a pointer presses as well as the switch. */
const wordsOf = (page: Page, name: SwitchName) =>
  control(page).getByText(name, { exact: true });
const note = (page: Page) => control(page).locator(".grouped-note");

const failureLine = (page: Page) => control(page).getByText(FAILURE);
/* What the page says without the settings open. */
const warnings = (page: Page) => page.locator("#board-warnings");
const busySwitches = (page: Page) =>
  page.locator('#notify input[aria-disabled="true"]');

/** Which switches are on, in their order on the page. */
async function expectSwitches(
  page: Page,
  ...on: [boolean, boolean, boolean]
): Promise<void> {
  await expect(switches(page)).toHaveCount(SWITCH_NAMES.length);
  for (const [index, name] of SWITCH_NAMES.entries())
    await expect(switchOf(page, name), name).toBeChecked({
      checked: on[index],
    });
}

/** The switch is as given and can be pressed again. */
async function expectSet(
  page: Page,
  name: SwitchName,
  on: boolean,
): Promise<void> {
  await expect(switchOf(page, name)).toBeChecked({ checked: on });
  await expect(switchOf(page, name)).toBeEnabled();
}

const heldSubscription = (page: Page) =>
  page.evaluate((key) => sessionStorage.getItem(key), SUBSCRIPTION_KEY);

async function subscribeByTap(page: Page): Promise<void> {
  await switchOf(page, "Something needs you").click();
  await expectSet(page, "Something needs you", true);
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

    await expectSwitches(page, false, false, false);

    await wordsOf(page, "Something needs you").click();

    await expectSwitches(page, true, false, true);
    await expectSet(page, "Something needs you", true);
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

    await switchOf(page, "A turn ends").click();

    await expectSwitches(page, true, true, true);
    await expectSet(page, "A turn ends", true);
    const all = { needsYou: true, turnEnded: true, reports: true };
    expect(posted()).toEqual([
      ["/subscriptions/check", { endpoint: ENDPOINT, ...all }],
    ]);

    await switchOf(page, "A report to read").click();

    await expectSet(page, "A report to read", false);
    expect(posted()).toEqual([
      ["/subscriptions/check", { endpoint: ENDPOINT, ...all, reports: false }],
    ]);

    const seen = boardRequest(page, "?visibleTo=made-up-id");
    await page.reload();
    await seen;
    await openSettings(page, false);

    await expectSwitches(page, true, true, false);
    await expect
      .poll(posted, {
        message: "the opening compares, and sends nothing again",
      })
      .toEqual([["/subscriptions/check", { endpoint: ENDPOINT }]]);

    await switchOf(page, "A report to read").click();

    await expectSet(page, "A report to read", true);
    expect(posted()).toEqual([
      ["/subscriptions/check", { endpoint: ENDPOINT, ...all }],
    ]);

    await switchOf(page, "Something needs you").click();

    await expectSet(page, "Something needs you", false);
    expect(posted()).toEqual([
      ["/subscriptions/check", { endpoint: ENDPOINT, ...all, needsYou: false }],
    ]);

    await switchOf(page, "A turn ends").click();

    await expectSet(page, "A turn ends", false);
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
    await switchOf(page, "A report to read").click();

    await expectSet(page, "A report to read", false);
    await expectSwitches(page, false, false, false);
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
    await switchOf(page, "Something needs you").click();
    await expectSwitches(page, true, false, true);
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
    await switchOf(page, "A turn ends").click();

    await expectSwitches(page, true, true, true);
    await expectSet(page, "A turn ends", true);
    /* Only the three switches: the caller is told of no reason. */
    await expect(note(page)).toHaveCount(0);
    expect(posted()).toEqual([]);
  },
);

test(
  "a refused subscription is said as the switch is put back and can be pressed again",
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
    await expectSwitches(page, false, false, false);
    await control(page).evaluate((notify, failure) => {
      const steps: { failure: boolean; enabled: boolean }[] = [];
      Object.assign(window, { notifySteps: steps });
      new MutationObserver(() =>
        steps.push({
          failure: notify.textContent!.includes(failure),
          enabled: Array.from(notify.querySelectorAll("input")).every(
            (input) => input.getAttribute("aria-disabled") !== "true",
          ),
        }),
      ).observe(notify, {
        subtree: true,
        childList: true,
        attributes: true,
        characterData: true,
      });
    }, PRESS_FAILURE);

    await switchOf(page, "Something needs you").click();

    await expect.poll(() => unsubscribing).toBe(true);
    await expect(busySwitches(page)).toHaveCount(3);
    await expectSwitches(page, true, false, true);
    await expect(note(page)).toHaveCount(0);

    letUnsubscribe();

    await expect(note(page)).toHaveText(
      PRESS_FAILURE + "there are too many devices.",
    );
    await expect(failureLine(page)).toHaveCount(0);
    await expect(warnings(page)).not.toContainText(
      "there are too many devices",
    );
    /* The reports are on where nothing is stored for them, and the browser now allows it. */
    await expectSwitches(page, false, false, true);
    await expect(busySwitches(page)).toHaveCount(0);
    const steps = await page.evaluate(
      () =>
        (
          window as unknown as {
            notifySteps: { failure: boolean; enabled: boolean }[];
          }
        ).notifySteps,
    );
    const disabled = steps.findIndex((step) => !step.enabled);
    expect(disabled, "the busy switches were recorded").toBeGreaterThan(-1);
    expect(
      steps.slice(disabled).filter((step) => step.failure !== step.enabled),
      "no step has the line or the enabled switches without the other",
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
    await expect(switches(page)).toHaveCount(3);
    await expect(busySwitches(page)).toHaveCount(0);
  },
);

test("at the desk the button of a warning comes by Tab before Pause all and the settings button", async ({
  page,
  sessions,
  isMobile,
}) => {
  test.skip(isMobile, "a phone has the settings button in its bar");
  await sessions.add();
  await standInPermission(page);
  await standInPushService(page);
  await standInFailingPushService(page);
  await standInHost(page, () => HOST_WITH_PUSH);
  await page.goto("/");
  await failAtOpening(page);
  await expect(page.locator("#pause-all-open")).toBeVisible();

  await warnings(page).getByRole("button", { name: "Open Settings" }).focus();

  for (const next of [
    "#pause-all-open",
    "#pause-target-open",
    "#settings-open",
  ]) {
    await page.keyboard.press("Tab");
    await expect(page.locator(next)).toBeFocused();
  }
});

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
  /* An action that is ticked leaves the group. */
  const expectNoneTicked = () =>
    expect(page.locator("#items-needs [data-item]")).toHaveCount(3);
  const first = switchOf(page, "Something needs you");
  await expect(rows).toHaveCount(3);
  await expect(rowOf(page, "shelf-01")).toBeVisible();
  await openSettings(page, isMobile);
  await expect(control(page)).toContainText("Push notifications are off");

  await first.focus();
  await page.keyboard.press("Space");

  await expectSwitches(page, true, false, true);
  await expect(first).toBeFocused();

  /* A checkbox is turned by Space alone. */
  await page.keyboard.press("Enter");
  await expectSwitches(page, true, false, true);

  await page.keyboard.press("Space");

  await expectSwitches(page, false, false, true);
  await expect(first).toBeFocused();
  if (!isMobile) await expectNoneTicked();
  await expect(focusedRow).toHaveCount(0);

  for (const key of ["j", "k", "/"]) {
    await page.keyboard.press(key);
    await expect(first, `${key} leaves the focus`).toBeFocused();
    await expect(focusedRow, `${key} moves to no row`).toHaveCount(0);
  }
  await expect(page.locator("#q:focus")).toHaveCount(0);

  const words = wordsOf(page, "A turn ends");
  if (isMobile) await words.tap();
  else await words.click();
  await expectSwitches(page, false, true, true);

  /* A phone's settings lie over the sessions list, where no items are drawn. */
  if (isMobile) {
    await page.keyboard.press("Escape");
    await expect(settingsSheet(page)).toBeHidden();
    await page.locator(`#tab-${sid}`).click();
    await expectNoneTicked();
  }
  expect(posted()).toEqual([]);
});

test("a switch keeps the focus while its press is worked on, and ignores presses until then", async ({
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
  const first = switchOf(page, "Something needs you");
  const expectSwitchedOn = () => expectSwitches(page, true, false, true);

  await first.focus();
  await page.keyboard.press("Space");

  await expect.poll(() => subscribing).toBe(true);
  await expectSwitchedOn();
  await expect(busySwitches(page)).toHaveCount(3);
  await expect(first).toBeFocused();

  await page.keyboard.press("Space");
  await page.keyboard.press("Enter");

  await expectSwitchedOn();
  await expect(busySwitches(page)).toHaveCount(3);
  await expect(first).toBeFocused();

  /* Forced, as a busy switch counts as disabled, which a press would wait out. */
  const words = wordsOf(page, "A turn ends");
  if (isMobile) await words.tap({ force: true });
  else await words.click({ force: true });
  await expectSwitchedOn();
  await expect(busySwitches(page)).toHaveCount(3);
  await first.focus();

  letSubscribe();

  await expect(busySwitches(page)).toHaveCount(0);
  await expectSwitchedOn();
  await expect(first).toBeFocused();
  const on = { needsYou: true, turnEnded: false, reports: true };
  expect(posted(), "the ignored keys have sent nothing").toEqual([
    ["/subscriptions/check", { endpoint: ENDPOINT, ...on }],
    ["/subscriptions", { endpoint: ENDPOINT, keys: KEYS, ...on }],
  ]);

  await page.keyboard.press("Space");

  await expectSwitches(page, false, false, true);
  await expect(busySwitches(page)).toHaveCount(0);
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
    "Notifications on this device Add to Home Screen, then open the board from there.",
  );
  await expect(control(page)).toBeVisible();
  await expect(switches(page)).toHaveCount(0);
});

test(
  "a browser that offers no notifications is told so and shown no switch",
  { tag: "@any-size" },
  async ({ page }) => {
    await page.addInitScript(() =>
      Reflect.deleteProperty(window, "Notification"),
    );
    await page.goto("/");
    await openSettings(page, false);

    await expect(note(page)).toHaveText(
      "Browser notifications are unavailable: this browser does not offer them.",
    );
    await expect(switches(page)).toHaveCount(0);
  },
);

test("a switch is shown by a browser that draws one itself and by one that does not", async ({
  page,
  openPage,
  isMobile,
}, { project }) => {
  await standInPermission(page);
  const other = await openPage(project.use);
  await standInPermission(other);
  /* Stand-ins for a browser that knows the `switch` attribute and for one that does not. */
  await page.addInitScript(() =>
    Object.defineProperty(HTMLInputElement.prototype, "switch", {
      configurable: true,
      get(this: HTMLInputElement) {
        return this.hasAttribute("switch");
      },
      set(this: HTMLInputElement, on: boolean) {
        this.toggleAttribute("switch", on);
      },
    }),
  );
  await other.addInitScript(() => {
    Reflect.deleteProperty(HTMLInputElement.prototype, "switch");
  });

  for (const [shown, drawn] of [
    [page, false],
    [other, true],
  ] as const) {
    await shown.goto("/");
    await openSettings(shown, isMobile);
    await expect(switches(shown)).toHaveCount(3);
    const first = switchOf(shown, "Something needs you");
    await expect(first).toBeVisible();
    await expect(first).toHaveAttribute("switch");
    if (drawn) await expect(first).toHaveClass(/\bdrawn\b/);
    else await expect(first).not.toHaveClass(/\bdrawn\b/);
  }
  const { width, height } = await rectangleOf(
    switchOf(other, "Something needs you"),
  );
  expect({ width, height }, "the size of a drawn switch").toEqual(
    isMobile ? { width: 51, height: 31 } : { width: 38, height: 22 },
  );
});

/** Stands for the browser's notifications, allowed, and keeps each one the page raises. */
async function standInNotifications(page: Page): Promise<void> {
  await page.addInitScript(() => {
    const raised: object[] = [];
    const Raised = function (
      title: string,
      { body, tag }: NotificationOptions,
    ) {
      const one = { title, body, tag, onclick: null, close: () => {} };
      raised.push(one);
      return one;
    };
    Object.assign(window, {
      Notification: Object.assign(Raised, { permission: "granted" }),
      raised,
    });
  });
}

type Raised = {
  title: string;
  body: string;
  tag: string;
  onclick: () => void;
};

const raisedWords = (page: Page) =>
  page.evaluate(() =>
    (window as unknown as { raised: Raised[] }).raised.map(
      ({ title, body }) => [title, body],
    ),
  );

/* Only a hidden page raises a notification. */
const hide = (page: Page) =>
  page.evaluate(() => {
    Object.defineProperties(document, {
      hidden: { configurable: true, get: () => true },
      visibilityState: { configurable: true, get: () => "hidden" },
    });
    document.dispatchEvent(new Event("visibilitychange"));
  });

for (const { name, needsYou, turnEnded } of [
  { name: "what needs you", needsYou: true, turnEnded: false },
  { name: "ended turns", needsYou: false, turnEnded: true },
])
  test(
    `with only the switch for ${name} on, a stop on an error and an ended turn give one notification`,
    { tag: "@any-size" },
    async ({ page, board, sessions }) => {
      await standInNotifications(page);
      await standInPushService(page);
      await standInHost(page, () => HOST_WITH_PUSH);
      await page.addInitScript(
        ([needsYou, turnEnded]) => {
          if (needsYou)
            localStorage.setItem("agent-board.browser-notifications", "on");
          if (turnEnded)
            localStorage.setItem("agent-board.turn-notifications", "on");
        },
        [needsYou, turnEnded],
      );
      const working = { turn: { state: "working", minutes: 1 } } as const;
      const [stopped, ended] = await sessions.addAll([working, working]);
      await page.clock.install();
      await page.goto(`/#${ended.sid}`);
      await expect(page.locator(`[id="tab-${stopped.sid}"]`)).toBeAttached();
      await hide(page);

      const stop = [
        stopped.sid,
        { event: "StopFailure", errorKind: "rate_limit" },
      ] as const;
      const end = [ended.sid, { event: "Stop" }] as const;
      /* The one to be left out happens first: once the other is raised, its time has passed. */
      for (const [sid, fields] of needsYou ? [end, stop] : [stop, end])
        await board.request(`api/sessions/${sid}/events`, {
          name: sid,
          at: new Date().toISOString(),
          ...fields,
        });

      await expect
        .poll(async () => {
          await poll(page);
          return raisedWords(page);
        })
        .toEqual([
          needsYou
            ? [
                "Stopped on an error",
                `${stopped.title}: the rate limit was reached`,
              ]
            : ["Turn ended", ended.title],
        ]);

      if (!needsYou) return;
      await page.evaluate(() =>
        (window as unknown as { raised: Raised[] }).raised[0].onclick(),
      );
      await expect(page).toHaveURL(new RegExp(`#${stopped.sid}$`));
    },
  );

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
  await expect(
    page.locator('.message-box[data-place="control"]'),
  ).toBeVisible();

  await tap({ sid: first.sid, view: "overview" });

  await expect(page).toHaveURL(new RegExp(`#${first.sid}$`));
  await expect(page.locator("#bar-name")).toHaveText(first.title);
  await expect(page.locator('.message-box[data-place="control"]')).toBeHidden();
});
