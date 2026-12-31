/* Asks for the usage of the subscriptions and for the machine's CPU and memory, for as long as the
   page is in sight and the host is reached. */

import { computed } from "@preact/signals";
import type { Signal } from "@preact/signals";

import { hostReached } from "./host-reached.ts";
import type { Answered } from "./rules/answered.ts";
import {
  isMachineMissing,
  isMachineReply,
  isUnmetered,
} from "./rules/machine-meters.ts";
import { isUsageReply } from "./rules/usage-accounts.ts";
import { getForReply } from "./server.ts";
import type { Reply } from "./server.ts";
import { machine } from "./stores/machine.ts";
import { isUsageFromBeforeAbsence, usage } from "./stores/usage.ts";

const GIVEN_UP_AFTER_MS = 20000;

/* `pause` is the least time from the end of a request to the next one, `apart` the least time
   between the starts of two. */
type Pace = { pause: number; apart: number };

const EACH_MINUTE: Pace = { pause: 0, apart: 60000 };
const MACHINE: Pace = { pause: 5000, apart: 0 };

type Route<Body> = {
  path: string;
  held: Signal<Answered<Body>>;
  isReply: (body: unknown) => body is Body;
  /** Null where asking again would bring nothing new. */
  pace: (held: Answered<Body>) => Pace | null;
  /** For a route of which nothing is told from the time of its answer: an answer that says what is
      held already is not taken, so that nothing is drawn for it. */
  keepsSame?: boolean;
  /** Whether what is held is let go when the host is no longer reached. */
  isOnlyTrueNow?: (held: Answered<Body>) => boolean;
  /** Says that the host was lost after what is held arrived, until an answer is taken. */
  isFromBeforeAbsence?: Signal<boolean>;
};

const isReached = computed(hostReached);

export function followResources(): void {
  follow({
    path: "usage",
    held: usage,
    isFromBeforeAbsence: isUsageFromBeforeAbsence,
    isReply: isUsageReply,
    pace: (held) => {
      if (held.kind === "absent") return null;
      if (held.kind === "answered" && !held.reply.enabled) return null;
      return EACH_MINUTE;
    },
  });
  follow({
    path: "machine",
    held: machine,
    isReply: isMachineReply,
    pace: (held) => {
      if (held.kind === "absent") return null;
      if (held.kind === "answered" && isUnmetered(held.reply))
        return EACH_MINUTE;
      return MACHINE;
    },
    keepsSame: true,
    isOnlyTrueNow: (held) => !isMachineMissing(held),
  });
}

/* One request of a route at a time, the next one timed from the end of the last, and none while the
   host is not reached. */
function follow<Body>(route: Route<Body>): void {
  const { path, held, isReply, pace, keepsSame = false } = route;
  const { isOnlyTrueNow, isFromBeforeAbsence } = route;
  let underWay: AbortController | null = null;
  let startedAt = -Infinity;
  let next: ReturnType<typeof setTimeout> | undefined;
  /* What is held may be from before the host was away, or from a proxy that answered for it: until
     the host has answered, no pace of "never" counts. */
  let hasAnswered = false;

  function askAfter(wait: (pace: Pace) => number): void {
    clearTimeout(next);
    const now = pace(held.peek()) ?? (hasAnswered ? null : EACH_MINUTE);
    if (!now || underWay || document.hidden || !isReached.peek()) return;
    const untilApart = startedAt + now.apart - Date.now();
    next = setTimeout(ask, Math.max(0, wait(now), untilApart));
  }

  async function ask(): Promise<void> {
    const request = new AbortController();
    underWay = request;
    startedAt = Date.now();
    const limit = setTimeout(() => request.abort(), GIVEN_UP_AFTER_MS);
    const reply = await getForReply(path, request.signal).catch(() => null);
    clearTimeout(limit);
    if (underWay !== request) return;
    underWay = null;
    if (reply) take(reply);
    askAfter(({ pause }) => pause);
  }

  function take({ ok, status, body }: Reply): void {
    if (status === 404) held.value = { kind: "absent" };
    else if (!ok || !isReply(body)) return;
    else if (!(keepsSame && saysWhatIsHeld(body)))
      held.value = { kind: "answered", reply: body, at: Date.now() };
    hasAnswered = true;
    if (isFromBeforeAbsence) isFromBeforeAbsence.value = false;
  }

  function startOver(): void {
    startedAt = -Infinity;
    hasAnswered = false;
    askAfter(() => 0);
  }

  function stop(): void {
    clearTimeout(next);
    underWay?.abort();
    underWay = null;
    if (isFromBeforeAbsence && held.peek().kind === "answered")
      isFromBeforeAbsence.value = true;
    if (isOnlyTrueNow?.(held.peek())) held.value = { kind: "awaited" };
  }

  function saysWhatIsHeld(body: Body): boolean {
    const before = held.peek();
    return (
      before.kind === "answered" &&
      JSON.stringify(before.reply) === JSON.stringify(body)
    );
  }

  document.addEventListener("visibilitychange", () => askAfter(() => 0));
  isReached.subscribe((isReachedNow) => {
    if (isReachedNow) startOver();
    else stop();
  });
}
