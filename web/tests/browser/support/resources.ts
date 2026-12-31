/* Made-up answers to the two routes of the usage and the machine. The board of the suite runs with
   the usage off, but tells the figures of the computer that runs it. */

import type { BrowserContext, Page } from "@playwright/test";

import type {
  MachineReply,
  MachineSession,
  UsageAccount,
  UsageReply,
  UsageTold,
  UsageWindow,
} from "../../../src/payloads";

export const GIB = 2 ** 30;

/** Where the cases that look at usage set the page's clock, so that times left and ages stand. */
export const NOW = new Date("2026-03-04T10:00:00Z");

const after = (ms: number) => new Date(NOW.getTime() + ms).toISOString();

export function measured(
  sessionId: string,
  cpuPercent: number,
  gib = 1,
): MachineSession {
  return { sessionId, state: "ok", cpuPercent, memoryBytes: gib * GIB };
}

/** A machine's figures. `history` is one CPU percentage for every 5 s, a null leaves a hole. */
export function machineReply({
  history = [20, 35, 30, 42],
  usedGib = 6,
  totalGib = 16,
  sessions = [],
  other,
}: {
  history?: (number | null)[];
  usedGib?: number;
  totalGib?: number;
  sessions?: MachineSession[];
  other?: MachineReply["sessions"]["other"];
} = {}): MachineReply {
  const points = history.flatMap((percent, index) =>
    percent === null
      ? []
      : [{ at: after((index - history.length + 1) * 5000), percent }],
  );
  return {
    cpu: { state: "ok", percent: points.at(-1)?.percent, history: points },
    memory: {
      state: "ok",
      usedBytes: usedGib * GIB,
      totalBytes: totalGib * GIB,
      history: points.map(({ at }) => ({ at, usedBytes: usedGib * GIB })),
    },
    sessions: { state: "ok", list: sessions, other },
  };
}

export const MEASURING_MACHINE: MachineReply = {
  cpu: { state: "measuring", history: [] },
  memory: { state: "measuring", totalBytes: 16 * GIB, history: [] },
  sessions: { state: "measuring", list: [] },
};

export const UNMETERED_MACHINE: MachineReply = {
  cpu: { state: "not_available", history: [] },
  memory: { state: "not_available", history: [] },
  sessions: { state: "not_available", list: [] },
};

/** A window that resets so long after `NOW`. */
export function windowOf(percent: number, leftMs: number): UsageWindow {
  return { percent, resetsAt: after(leftMs) };
}

const HOUR = 3_600_000;

export function account(
  label: string,
  fields: Partial<UsageAccount> = {},
): UsageAccount {
  return {
    label,
    status: "ok",
    ageSeconds: 40,
    active: false,
    fiveHour: windowOf(62, 2 * HOUR + 19 * 60_000),
    sevenDay: windowOf(38, 71 * HOUR + 5 * 60_000),
    ...fields,
  };
}

export const NAMES = [
  "north",
  "south",
  "harbour",
  "pier-two",
  "lighthouse",
  "breakwater",
  "slipway",
  "boathouse",
];

/** Accounts of which none is in use, in the order in which they are shown: each nearer to a limit
 *  than the next. */
export function accounts(count: number): UsageAccount[] {
  return NAMES.slice(0, count).map((label, index) =>
    account(label, {
      fiveHour: windowOf(99 - index * 7, 4 * HOUR + 59 * 60_000),
      sevenDay: windowOf(8, 6 * 24 * HOUR + 23 * HOUR),
    }),
  );
}

export function usageReply(
  listed: UsageAccount[],
  fields: Partial<UsageTold> = {},
): UsageReply {
  return {
    enabled: true,
    state: "ok",
    intervalMinutes: 5,
    activeWithinMinutes: 20,
    readSecondsAgo: 40,
    accounts: listed,
    ...fields,
  };
}

/** What a case's machine says where it does not look at it. */
const CALM_MACHINE = machineReply();

/** Has every page of the context told the same of the machine, whatever computer runs the board. */
export async function calmMachine(context: BrowserContext): Promise<void> {
  await context.route("**/api/machine", (route) =>
    route.fulfill({ json: CALM_MACHINE }),
  );
}

/** A route that answers as a server without it does. */
export const MISSING = "missing";

type Answer<Reply> = Reply | typeof MISSING;

/** Answers both routes for one page. What is changed here is what the page's next request gets. */
export class Resources {
  usage: Answer<UsageReply>;
  machine: Answer<MachineReply>;
  /** How often each route has been asked. */
  readonly asked = { usage: 0, machine: 0 };

  private constructor(
    usage: Answer<UsageReply>,
    machine: Answer<MachineReply>,
  ) {
    this.usage = usage;
    this.machine = machine;
  }

  static async answer(
    page: Page,
    {
      usage = usageReply(accounts(2)),
      machine = machineReply(),
    }: {
      usage?: Answer<UsageReply>;
      machine?: Answer<MachineReply>;
    } = {},
  ): Promise<Resources> {
    const resources = new Resources(usage, machine);
    for (const name of ["usage", "machine"] as const)
      await page.route(`**/api/${name}`, (route) => {
        resources.asked[name] += 1;
        const reply = resources[name];
        return reply === MISSING
          ? route.fulfill({ status: 404, json: { error: "not found" } })
          : route.fulfill({ json: reply });
      });
    return resources;
  }
}
