/* A page with the sheet of a step, and a server that answers when the test says so. Its tests reset
   the modules and stand in for the clock. */

import { vi } from "vitest";

import type { ListsSnapshot } from "../../src/overview-lists.ts";

export type Asked = {
  url: string;
  signal: AbortSignal;
  answer: (body: unknown, status?: number) => Promise<void>;
  fail: () => Promise<void>;
};

/* The modules in a page in sight. */
export async function loaded() {
  const asked: Asked[] = [];
  const page = Object.assign(new EventTarget(), { hidden: false });
  vi.stubGlobal("document", page);
  vi.stubGlobal("fetch", (url: string, { signal }: { signal: AbortSignal }) => {
    const { promise, resolve, reject } = Promise.withResolvers<Response>();
    const settled = async () => {
      await vi.advanceTimersByTimeAsync(0);
    };
    asked.push({
      url,
      signal,
      answer: (body, status = 200) => {
        resolve(new Response(JSON.stringify(body), { status }));
        return settled();
      },
      fail: () => {
        reject(new TypeError("Failed to fetch"));
        return settled();
      },
    });
    return promise;
  });
  const { askEarlier, followOpenedStep, followSight } =
    await import("../../src/step-work.ts");
  const changes = await import("../../src/step-changes.ts");
  const { work } = await import("../../src/stores/step-work.ts");
  followSight();
  return {
    asked,
    work,
    follow: followOpenedStep,
    askEarlier,
    changes,
    show(hidden: boolean) {
      page.hidden = hidden;
      page.dispatchEvent(new Event("visibilitychange"));
    },
    last: () => asked[asked.length - 1]!,
  };
}

/* The lists with the sheet of a step open. Only what is read of them is there. */
export const opened = (inProgress = true, task: string | null = "2") =>
  ({
    sid: "a b",
    opened: {
      kind: "step",
      step: { address: { phase: "1/x", task }, inProgress },
    },
  }) as unknown as ListsSnapshot;

export const closed = {
  sid: "a b",
  opened: null,
} as unknown as ListsSnapshot;
