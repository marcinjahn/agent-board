/* Asks for the usage of the subscriptions and for the machine's CPU and memory, for as long as the
   page is in sight. */

import type { Signal } from "@preact/signals";

import type { Answered } from "./rules/answered.ts";
import { isMachineReply, isUnmetered } from "./rules/machine-meters.ts";
import { isUsageReply } from "./rules/usage-accounts.ts";
import { getForReply } from "./server.ts";
import type { Reply } from "./server.ts";
import { machine } from "./stores/machine.ts";
import { usage } from "./stores/usage.ts";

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
};

export function followResources(): void {
  follow({
    path: "usage",
    held: usage,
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
  });
}

/* One request of a route at a time, the next one timed from the end of the last. */
function follow<Body>(route: Route<Body>): void {
  const { path, held, isReply, pace, keepsSame = false } = route;
  let isAsking = false;
  let startedAt = -Infinity;
  let next: ReturnType<typeof setTimeout> | undefined;

  function askAfter(wait: (pace: Pace) => number): void {
    clearTimeout(next);
    const now = pace(held.peek());
    if (!now || isAsking || document.hidden) return;
    const untilApart = startedAt + now.apart - Date.now();
    next = setTimeout(ask, Math.max(0, wait(now), untilApart));
  }

  async function ask(): Promise<void> {
    isAsking = true;
    startedAt = Date.now();
    const request = new AbortController();
    const limit = setTimeout(() => request.abort(), GIVEN_UP_AFTER_MS);
    const reply = await getForReply(path, request.signal).catch(() => null);
    clearTimeout(limit);
    isAsking = false;
    if (reply) take(reply);
    askAfter(({ pause }) => pause);
  }

  function take({ ok, status, body }: Reply): void {
    if (status === 404) held.value = { kind: "absent" };
    else if (ok && isReply(body) && !(keepsSame && saysWhatIsHeld(body)))
      held.value = { kind: "answered", reply: body, at: Date.now() };
  }

  function saysWhatIsHeld(body: Body): boolean {
    const before = held.peek();
    return (
      before.kind === "answered" &&
      JSON.stringify(before.reply) === JSON.stringify(body)
    );
  }

  document.addEventListener("visibilitychange", () => askAfter(() => 0));
  askAfter(() => 0);
}
