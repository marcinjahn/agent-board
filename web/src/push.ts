/* What a tap on a notification switch does, and the subscription to push notifications: the page
   registers the worker, makes and drops the subscription and has the host hold the same.
   `rules/push-rules.ts` decides, and the control draws itself from `stores/notifications.ts`. */

import type {
  PushCheckReply,
  PushReply,
  PushSubscriptionReply,
  Refusal,
} from "./payloads.ts";
import { str } from "./rules/notification-rules.ts";
import * as PushRules from "./rules/push-rules.ts";
import type { Switches } from "./rules/push-rules.ts";
import type { TappedNotice } from "./rules/tapped-notice.ts";
import { getForReply, sendForReply, serverAddress } from "./server.ts";
import type { Reply } from "./server.ts";
import * as NotificationStore from "./stores/notifications.ts";
import type { PushCause } from "./stores/notifications.ts";
import * as Remembered from "./stores/remembered.ts";

const PUSH_WAIT_MS = 30000;
/* The type of the message service-worker.js sends for a tap on a notification. */
const NOTIFICATION_TAPPED = "agent-board-notification";
const NOT_REACHED: Reply = { ok: false, status: 0, body: null };

/* The host's answer to a request about push notifications that is no success. `status` is 0 when the
   host was not reached. */
class PushRefusal extends Error {
  readonly status: number;
  readonly sentence: string;

  constructor({ status, body }: Reply) {
    super("HTTP " + status);
    this.status = status;
    this.sentence = str((body as Partial<Refusal> | null)?.error);
  }
}

/* `status` is null for a failure of the browser. */
function failureOf(error: unknown): {
  status: number | null;
  sentence: string;
} {
  return error instanceof PushRefusal
    ? { status: error.status, sentence: error.sentence }
    : { status: null, sentence: "" };
}

/* Follows the taps on push notifications while the board is open and the switches of other tabs. */
export function followNotifications(
  openTapped: (notice: TappedNotice) => void,
): void {
  if ("serviceWorker" in navigator)
    navigator.serviceWorker.addEventListener(
      "message",
      ({ data }: MessageEvent) => {
        const notice = tappedNotice(data);
        if (notice) openTapped(notice);
      },
    );
  window.addEventListener("storage", ({ key }) => {
    if (
      key === null ||
      Object.values(NotificationStore.SWITCH_KEYS).includes(key)
    )
      NotificationStore.readSwitchFacts();
  });
}

/* The notification a message of the worker says was tapped; null for any other message. */
function tappedNotice(message: unknown): TappedNotice | null {
  const { type, sid, view, item } = (message || {}) as Partial<TappedNotice> & {
    type?: unknown;
  };
  return type === NOTIFICATION_TAPPED && sid
    ? { sid, view: view ?? null, item: str(item) || null }
    : null;
}

/* ---------- a tap on a switch ---------- */

function noSwitchOn(): boolean {
  return PushRules.noneOn(NotificationStore.storedSwitches());
}

/* Only switching on asks the browser; switching off leaves its permission alone. A press while the
   work of another runs does nothing, so that the two never change the subscription at once. */
export function switchNotifications(name: keyof Switches, on: boolean): void {
  if (NotificationStore.pendingSwitch.value) return;
  NotificationStore.pushFailure.value = null;
  const before = NotificationStore.storedSwitches()[name];
  const carryOut = (work: () => Promise<unknown>) =>
    carryOutTap(name, on, before, work);
  if (!on) {
    NotificationStore.storeSwitch(name, false);
    if (noSwitchOn()) Remembered.storeValue(Remembered.NOTIFIED_KEY, null);
    if (Remembered.storedValue(Remembered.PUSH_DEVICE_KEY) === null)
      NotificationStore.readSwitchFacts();
    else carryOut(switchPushOff);
    return;
  }
  if (Notification.permission === "granted") {
    NotificationStore.storeSwitch(name, true);
    if (pushPossible()) carryOut(subscribeByTap);
    else NotificationStore.readSwitchFacts();
    return;
  }
  carryOut(() =>
    Promise.resolve(Notification.requestPermission()).then((result) => {
      if (result !== "granted") return;
      NotificationStore.storeSwitch(name, true);
      NotificationStore.readSwitchFacts();
      return pushPossible() ? subscribeByTap() : undefined;
    }),
  );
}

/* Shows the switch as tapped and keeps the switches from acting until `work` ends. If it fails, the
   switch is stored as it was `before` and why is noted. The work is started at once: a browser asks
   for permission only while it handles the tap. */
function carryOutTap(
  name: keyof Switches,
  on: boolean,
  before: boolean,
  work: () => Promise<unknown>,
): void {
  NotificationStore.pendingSwitch.value = { name, on };
  NotificationStore.readSwitchFacts();
  new Promise((resolve) => resolve(work()))
    .catch((error) => {
      NotificationStore.storeSwitch(name, before);
      NotificationStore.pushFailure.value = {
        cause: "press",
        on,
        ...failureOf(error),
      };
    })
    .then(() => {
      NotificationStore.pendingSwitch.value = null;
      NotificationStore.readSwitchFacts();
    });
}

/* ---------- the subscription ---------- */

/* Whether this browser could be subscribed, as far as is known. */
function pushPossible(): boolean {
  const host = NotificationStore.pushHost.value;
  return pushOffered() && (!host || host.maySubscribe === true);
}

function pushOffered(): boolean {
  return "serviceWorker" in navigator && "PushManager" in window;
}

/* Whatever is no success rejects with a PushRefusal. */
function askPushHost(): Promise<PushReply> {
  return getForReply("push")
    .catch(() => NOT_REACHED)
    .then((reply) => {
      if (!reply.ok) throw new PushRefusal(reply);
      const host = (reply.body ?? {}) as PushReply;
      NotificationStore.pushHost.value = host;
      NotificationStore.readSwitchFacts();
      return host;
    });
}

/* Brings the subscription up to date each time the page is opened. Whatever fails is tried again
   at the next opening. */
export function openPush(): void {
  if (
    NotificationStore.pushOpening.value ||
    NotificationStore.pendingSwitch.value
  )
    return;
  NotificationStore.pushOpening.value = askPushHost()
    .then(updatePush)
    .catch(() => {})
    .then(() => {
      NotificationStore.pushOpening.value = null;
      NotificationStore.readSwitchFacts();
    });
}

/* A tap waits for the opening under way, so that the two never change the subscription at once. */
function afterPushOpening<Result>(
  work: () => Result | Promise<Result>,
): Promise<Result> {
  return Promise.resolve(NotificationStore.pushOpening.value).then(work);
}

function updatePush(host: PushReply): Promise<unknown> | undefined {
  if (!pushOffered()) return;
  return Promise.resolve(host.maySubscribe ? registerWorker() : null)
    .then(heldSubscription)
    .then((subscription): Promise<unknown> | undefined => {
      const step = PushRules.opening({
        device: Remembered.storedValue(Remembered.PUSH_DEVICE_KEY),
        on: NotificationStore.storedSwitches(),
        permission: NotificationStore.permission(),
        maySubscribe: host.maySubscribe,
        subscribed: !!subscription,
        sameKey: host.maySubscribe && madeWithKey(subscription, host.publicKey),
      });
      if (step === "drop") return dropPush();
      if (step === "subscribe" && host.maySubscribe)
        return subscribePush(host.publicKey, "opening");
      if (step === "check" && subscription)
        return checkPush(subscription, "opening");
    });
}

function subscribeByTap(): Promise<void> {
  return afterPushOpening(
    () => NotificationStore.pushHost.value || askPushHost(),
  ).then((host) => {
    if (host.maySubscribe) return subscribePush(host.publicKey, "press");
  });
}

function switchPushOff(): Promise<unknown> {
  return afterPushOpening((): Promise<unknown> => {
    if (noSwitchOn()) return dropPush();
    return heldSubscription().then((subscription) => {
      if (subscription)
        return holdPush(subscription, NotificationStore.storedSwitches());
    });
  });
}

function registerWorker(): Promise<ServiceWorkerRegistration> {
  return navigator.serviceWorker.register(serverAddress("service-worker.js"), {
    updateViaCache: "none",
  });
}

/* The subscription this browser has, or null. */
function heldSubscription(): Promise<PushSubscription | null> {
  return navigator.serviceWorker
    .getRegistration()
    .then((registration) =>
      registration ? registration.pushManager.getSubscription() : null,
    );
}

function madeWithKey(
  subscription: PushSubscription | null,
  publicKey: string,
): boolean {
  return (
    !!subscription &&
    PushRules.sameKey(subscription.options.applicationServerKey, publicKey)
  );
}

/* `promise`, or a failure after PUSH_WAIT_MS: a browser may never settle the ones it is used for,
   and the switches wait for them. */
function inTime<Result>(promise: Promise<Result>): Promise<Result> {
  return new Promise((resolve, reject) => {
    const timer = setTimeout(
      () => reject(new Error("the browser did not answer")),
      PUSH_WAIT_MS,
    );
    promise.then(resolve, reject).then(() => clearTimeout(timer));
  });
}

/* Subscribes this browser with the host's key and has the host hold it. A failure is passed on. */
function subscribePush(publicKey: string, cause: PushCause): Promise<void> {
  return registerWorker()
    .then(() => inTime(navigator.serviceWorker.ready))
    .then(({ pushManager }) =>
      pushManager.getSubscription().then((subscription) => {
        if (subscription && madeWithKey(subscription, publicKey))
          return subscription;
        return Promise.resolve(subscription && subscription.unsubscribe()).then(
          () =>
            inTime(
              pushManager.subscribe({
                userVisibleOnly: true,
                applicationServerKey: PushRules.keyBytes(publicKey),
              }),
            ),
        );
      }),
    )
    .then((subscription) =>
      holdPush(subscription, NotificationStore.storedSwitches()).then(
        (answer) => {
          if (!answer.held) return storePush(subscription);
        },
      ),
    )
    .catch(async (error) => {
      await pushFailed(error, cause, false);
      throw error;
    });
}

function checkPush(
  subscription: PushSubscription,
  cause: PushCause,
): Promise<unknown> {
  return holdPush(subscription)
    .then((answer): Promise<unknown> | undefined => {
      const on = NotificationStore.storedSwitches();
      const step = PushRules.afterCheck(answer, on);
      if (step === "store") return storePush(subscription);
      if (step === "switch") return holdPush(subscription, on);
    })
    .catch((error) => pushFailed(error, cause, true));
}

/* Asks whether the host holds the subscription, and with `on` also sets its switches there. */
function holdPush(
  subscription: PushSubscription,
  on?: Switches,
): Promise<PushCheckReply> {
  return postPush(
    "/check",
    PushRules.checkRequest(subscription.endpoint, on),
  ).then((reply) => {
    const answer = reply as PushCheckReply;
    if (answer.held) rememberDevice(answer.id);
    return answer;
  });
}

function storePush(subscription: PushSubscription): Promise<void> {
  const body = PushRules.storeRequest(
    subscription,
    NotificationStore.storedSwitches(),
  );
  return postPush("", body).then((reply) =>
    rememberDevice((reply as PushSubscriptionReply).id),
  );
}

function rememberDevice(id: string): void {
  Remembered.storeValue(Remembered.PUSH_DEVICE_KEY, id);
  NotificationStore.pushFailure.value = null;
}

/* The body of the host's answer; whatever is no success rejects with a PushRefusal. */
function postPush(path: string, body: unknown): Promise<unknown> {
  return sendForReply("push/subscriptions" + path, body)
    .catch(() => NOT_REACHED)
    .then((reply) => {
      if (reply.ok && reply.body) return reply.body;
      throw new PushRefusal(reply);
    });
}

/* Gives up the subscription where the failure ends it. `subscribed` says whether the browser already
   had one made with the host's key. A failed press is noted by carryOutTap(), so only that of an
   opening is noted here. */
function pushFailed(
  error: unknown,
  cause: PushCause,
  subscribed: boolean,
): Promise<void> | undefined {
  const { status, sentence } = failureOf(error);
  const device = Remembered.storedValue(Remembered.PUSH_DEVICE_KEY);
  const givesUp = PushRules.givesUp(device, status);
  // A host that is away or failing goes unsaid while the device stays subscribed.
  const unsaid = subscribed && !givesUp && status !== null;
  if (cause === "opening" && !unsaid)
    NotificationStore.pushFailure.value = {
      cause,
      reason: PushRules.openingFailureReason(status, sentence),
    };
  if (!givesUp) return;
  return heldSubscription()
    .then((subscription) => subscription && subscription.unsubscribe())
    .catch(() => {})
    .then(forgetDevice);
}

/* Whatever fails here is passed over: the host removes a subscription that has ended at its next
   send. The id goes last, so that a page closed halfway drops the subscription at its next
   opening. */
function dropPush(): Promise<void> {
  NotificationStore.pushFailure.value = null;
  return heldSubscription()
    .then((subscription) => {
      if (!subscription) return;
      const { endpoint } = subscription;
      return subscription
        .unsubscribe()
        .catch(() => {})
        .then(() => postPush("/forget", { endpoint }));
    })
    .catch(() => {})
    .then(forgetDevice);
}

function forgetDevice(): void {
  Remembered.storeValue(Remembered.PUSH_DEVICE_KEY, null);
}
