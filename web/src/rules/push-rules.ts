/* The rules of the page's subscription to push notifications. The page gathers the facts from the
   browser and the host and carries out what these functions answer.

   `on` is the switches as stored, `{needsYou, turnEnded, reports}`, whatever the browser's
   permission is. `device` is the id the host gave when this browser was subscribed by a tap, the
   only sign that it ever was. */

import type { PushCheckReply, PushReply } from "../payloads.ts";

export type Switches = {
  needsYou: boolean;
  turnEnded: boolean;
  reports: boolean;
};

export type BrowserFacts = {
  secure: boolean;
  offered: boolean;
  permission: NotificationPermission | undefined;
  standalone: boolean | undefined;
};

export type OpeningFacts = {
  device: string | null;
  on: Switches;
  permission: NotificationPermission | undefined;
  maySubscribe: boolean;
  subscribed: boolean;
  sameKey: boolean;
};

type BrowserSubscription = {
  endpoint: string;
  keys: { p256dh: string; auth: string };
};

export type StoreRequest = BrowserSubscription & Switches;

export type CheckRequest = { endpoint: string } & Partial<Switches>;

/* `on` is what the switch was pressed to, `sentence` the host's own reason, "" for none. `status` is
   as in givesUp(). */
export type FailedPress = {
  on: boolean;
  status: number | null;
  sentence: string;
};

var NOT_SECURE =
  "Browser notifications are unavailable here: this address is not a secure origin. They work at the board's https address, and at its loopback address on the computer that runs it.";
var NOT_ON_HOME_SCREEN = "Add to Home Screen, then open the board from there.";
var NOT_OFFERED =
  "Browser notifications are unavailable: this browser does not offer them.";
var DENIED =
  "Browser notifications are unavailable: they are blocked for this page in the browser's settings.";

/* Why notifications cannot be used, or "". `standalone` is a boolean only in Apple's browsers,
   and false there in a tab, which offers no notifications until the page is on the Home
   Screen. */
function unavailable(facts: BrowserFacts): string {
  if (!facts.secure) return NOT_SECURE;
  if (!facts.offered)
    return facts.standalone === false ? NOT_ON_HOME_SCREEN : NOT_OFFERED;
  return facts.permission === "denied" ? DENIED : "";
}

/* `host` is the answer of `GET api/push`, null for none. */
function hostLine(host: PushReply | null): string {
  if (!host || host.on !== false) return "";
  return (
    "Push notifications are off on the board's computer (AGENT_BOARD_PUSH_NOTIFICATIONS): " +
    host.reason +
    "."
  );
}

function failureLine(reason: string | null | undefined): string {
  var why = withoutFullStop(reason || "the browser could not subscribe");
  return (
    "This device is notified only while the board is open here: " + why + "."
  );
}

/* Why subscribing failed as the page was opened, "" when the browser failed. `status` is as in
   givesUp(), `sentence` the host's own reason, "" for none. */
function openingFailureReason(status: number | null, sentence: string): string {
  if (status === null) return "";
  if (status === 0) return "could not reach the board";
  return sentence || "HTTP " + status;
}

/* Why a switch is back where it was before it was pressed. */
function pressFailureLine(press: FailedPress): string {
  if (press.status === 0) return "Could not reach the board. Try again.";
  return (
    "Could not change the notifications: " +
    withoutFullStop(pressFailureReason(press)) +
    "."
  );
}

function pressFailureReason(press: FailedPress): string {
  if (press.status !== null) return press.sentence || "HTTP " + press.status;
  return press.on
    ? "the browser could not subscribe"
    : "the browser did not answer";
}

function withoutFullStop(sentence: string): string {
  return sentence.replace(/\.+$/, "");
}

function keyBytes(publicKey: string): Uint8Array<ArrayBuffer> {
  var binary = atob(publicKey.replace(/-/g, "+").replace(/_/g, "/"));
  return Uint8Array.from(binary, function (character) {
    return character.charCodeAt(0);
  });
}

/* Whether a subscription whose `applicationServerKey` is `buffer` was made with `publicKey`. */
function sameKey(buffer: ArrayBuffer | null, publicKey: string): boolean {
  if (!buffer) return false;
  var held = new Uint8Array(buffer);
  var wanted = keyBytes(publicKey);
  return (
    held.length === wanted.length &&
    held.every(function (byte, index) {
      return byte === wanted[index];
    })
  );
}

function noneOn(on: Switches): boolean {
  return !on.needsYou && !on.turnEnded && !on.reports;
}

/* What an opening of the page does: "nothing", "drop", "subscribe" or "check". `subscribed` says
   whether the browser has a subscription, `sameKey` whether it was made with the host's key. */
function opening(
  facts: OpeningFacts,
): "nothing" | "drop" | "subscribe" | "check" {
  if (!facts.device) return "nothing";
  if (noneOn(facts.on)) return "drop";
  if (facts.permission !== "granted" || !facts.maySubscribe) return "nothing";
  return facts.subscribed && facts.sameKey ? "check" : "subscribe";
}

/* What follows the host's answer to a check: "store", "switch" or "keep". Storing renews the
   record and makes what waits count as known, so only a host that no longer holds the device is
   sent the subscription again. */
function afterCheck(
  answer: PushCheckReply,
  on: Switches,
): "store" | "switch" | "keep" {
  if (!answer.held) return "store";
  /* A server that sends no `reports` cannot hold that switch, so asking it to would not end. */
  var differs =
    answer.needsYou !== on.needsYou ||
    answer.turnEnded !== on.turnEnded ||
    (answer.reports !== undefined && answer.reports !== on.reports);
  return differs ? "switch" : "keep";
}

/* Whether a failed subscribing ends the subscription. `status` is the HTTP status of the host's
   answer, 0 when it was not reached, null when the browser failed. A device subscribed already
   outlasts a failure of the browser and a host that is away or failing, as the next opening tries
   again. */
function givesUp(device: string | null, status: number | null): boolean {
  if (!device) return true;
  return status !== null && status >= 400 && status < 500;
}

function withSwitches<Body extends object>(
  body: Body & Partial<Switches>,
  on: Switches,
): Body & Switches {
  body.needsYou = on.needsYou;
  body.turnEnded = on.turnEnded;
  body.reports = on.reports;
  return body as Body & Switches;
}

/* The body of `POST api/push/subscriptions`, from the browser's subscription. */
function storeRequest(
  subscription: Pick<PushSubscription, "toJSON">,
  on: Switches,
): StoreRequest {
  /* The type of the browser's API leaves open what every subscription has. */
  var json = subscription.toJSON() as BrowserSubscription;
  return withSwitches(
    {
      endpoint: json.endpoint,
      keys: { p256dh: json.keys.p256dh, auth: json.keys.auth },
    },
    on,
  );
}

/* The body of `POST api/push/subscriptions/check`; with `on` it also changes the switches. */
function checkRequest(endpoint: string, on?: Switches): CheckRequest {
  var body = { endpoint: endpoint };
  return on ? withSwitches(body, on) : body;
}

/* What follows `api/board`, so that the host knows this device has the board in sight. */
function boardQuery(device: string | null, visible: boolean): string {
  return device && visible ? "?visibleTo=" + encodeURIComponent(device) : "";
}

export {
  unavailable,
  hostLine,
  failureLine,
  openingFailureReason,
  pressFailureLine,
  noneOn,
  keyBytes,
  sameKey,
  opening,
  afterCheck,
  givesUp,
  storeRequest,
  checkRequest,
  boardQuery,
};
