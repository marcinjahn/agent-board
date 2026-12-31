import {
  expect,
  test as base,
  type BrowserContextOptions,
  type Page,
} from "@playwright/test";

import {
  startBoard,
  ThrowawayRun,
  type Session,
} from "../../../../scripts/lib/throwaway-board.mjs";
import { boardBinary } from "./board-binary";
import { watchForFaults } from "./page-faults";
import { calmMachine } from "./resources";
import { ScriptedTerminal } from "./scripted-terminal";
import { StandInHost } from "./stand-in-host";
import { checkSuiteFont, suiteFont } from "./suite-font";

export { expect };

/* Asked for while the tests are collected, so that a missing binary ends the run before any test. */
const BINARY = boardBinary();

type Board = Awaited<ReturnType<typeof startBoard>>;

const TITLES = [
  "Reading room bookings",
  "Story hour sign-up",
  "Donation intake",
  "Inter-library loans",
  "Printer quotas",
  "Local history archive",
  "Audio book licences",
  "Damaged book repairs",
];

type Added = { sid: string; title: string };

/** Sessions that one owner puts on the board and takes off it again. */
export class TestSessions {
  readonly #board: Board;
  readonly #prefix: string;
  readonly #sids: string[] = [];

  constructor(board: Board, prefix: string) {
    this.#board = board;
    this.#prefix = prefix;
  }

  /** Puts a session on the board and returns its made-up id and title. */
  async add(session: Partial<Session> = {}): Promise<Added> {
    const [added] = await this.addAll([session]);
    return added;
  }

  /**
   * Puts several sessions on the board, listed in this order. Each call waits up to two seconds
   * for the server to read the titles, so a test adds what it needs in one.
   */
  async addAll(sessions: Partial<Session>[]): Promise<Added[]> {
    const added = sessions.map((session, index) => {
      const number = this.#sids.length + index;
      const round = Math.floor(number / TITLES.length);
      return {
        sid: `${this.#prefix}-${number + 1}`,
        title:
          session.title ??
          TITLES[number % TITLES.length] + (round ? ` ${round + 1}` : ""),
      };
    });
    this.#sids.push(...added.map(({ sid }) => sid));
    await this.#board.addSessions(
      Object.fromEntries(
        added.map(({ sid, title }, index) => [
          sid,
          { ...sessions[index], title },
        ]),
      ),
    );
    return added;
  }

  async removeAll(): Promise<void> {
    for (const sid of this.#sids) await this.#board.removeSession(sid);
  }
}

/** A session without items that a worker keeps from one test to the next. */
class KeptSession {
  readonly #board: Board;
  #sessions: TestSessions | undefined;
  #added: Added | undefined;
  #made = 0;

  constructor(board: Board) {
    this.#board = board;
  }

  async get(): Promise<Added> {
    if (this.#added) return this.#added;
    this.#made += 1;
    this.#sessions = new TestSessions(this.#board, `kept-${this.#made}`);
    this.#added = await this.#sessions.add();
    return this.#added;
  }

  async remove(): Promise<void> {
    await this.#sessions?.removeAll();
    this.#sessions = undefined;
    this.#added = undefined;
  }
}

type TestFixtures = {
  /** Opens a page on a device of its own, next to the test's `page`. */
  openPage: (device: BrowserContextOptions) => Promise<Page>;
  sessions: TestSessions;
  removesKeptSession: void;
  terminal: ScriptedTerminal;
  faults: void;
};

type WorkerFixtures = {
  board: Board;
  kept: KeptSession;
  suiteFontChecked: void;
};

export const test = base.extend<TestFixtures, WorkerFixtures>({
  board: [
    async ({}, use) => {
      const run = new ThrowawayRun("browser-suite");
      try {
        await use(await startBoard(run, { binary: BINARY }));
      } finally {
        await run.end();
      }
    },
    { scope: "worker" },
  ],

  kept: [
    async ({ board }, use) => {
      await use(new KeptSession(board));
    },
    { scope: "worker" },
  ],

  suiteFontChecked: [
    async ({ browser, board }, use) => {
      await checkSuiteFont(browser, board.address);
      await use();
    },
    { scope: "worker", auto: suiteFont() !== undefined },
  ],

  baseURL: async ({ board }, use) => {
    await use(board.address);
  },

  /* The page keeps asking for the board, so a test can end while one of its routes still answers,
     and a route may expect the test's sessions in the reply. Playwright takes fixtures down in
     reverse, so depending on `sessions`, here and in `openPage`, ends the routes before the sessions
     are removed. */
  page: async ({ page, sessions: _outlivesThePage }, use) => {
    await use(page);
    await page.unrouteAll({ behavior: "wait" });
  },

  openPage: async ({ browser, baseURL, sessions: _outlivesThePages }, use) => {
    const opened: { page: Page; faults: string[] }[] = [];
    await use(async (device) => {
      const context = await browser.newContext({
        ...device,
        baseURL,
      });
      const faults = await watchForFaults(context, baseURL!);
      await calmMachine(context);
      const page = await context.newPage();
      opened.push({ page, faults });
      return page;
    });
    for (const { page, faults } of opened) {
      await page.unrouteAll({ behavior: "wait" });
      await page.context().close();
      expect(faults, "what no page may do").toEqual([]);
    }
  },

  sessions: async ({ board }, use, testInfo) => {
    const sessions = new TestSessions(board, `session-${testInfo.testId}`);
    await use(sessions);
    await sessions.removeAll();
  },

  /* A test has the board to itself, unless it takes the kept session. */
  removesKeptSession: [
    async ({ kept }, use) => {
      await kept.remove();
      await use();
    },
    { auto: true },
  ],

  terminal: [
    async ({ context }, use) => {
      const terminal = new ScriptedTerminal();
      await terminal.attach(context);
      await use(terminal);
    },
    { auto: true },
  ],

  faults: [
    async ({ context, baseURL }, use) => {
      const faults = await watchForFaults(context, baseURL!);
      await calmMachine(context);
      await use();
      expect(faults, "what no page may do").toEqual([]);
    },
    { auto: true },
  ],
});

/**
 * For tests that change nothing about their one session and add none. Its one plain session is on
 * the board already when the worker's last test took it too, which spares the wait of an `add`.
 */
export const testOnKeptSession = test.extend<{ keptSession: Added }>({
  // Takes the place of the removal, and is `auto` as that is.
  removesKeptSession: async ({}, use) => {
    await use();
  },

  keptSession: async ({ kept }, use) => {
    await use(await kept.get());
  },
});

/** For tests of what the page does while its host is slow, away or updated. */
export const testOnStandInHost = test.extend<{ host: StandInHost }>({
  host: async ({ board }, use) => {
    const host = await StandInHost.open(board.address);
    try {
      await use(host);
    } finally {
      await host.close();
    }
  },

  baseURL: async ({ host }, use) => {
    await use(host.address);
  },

  /* These tests open their pages in the context and set routes on it, which end before the sessions
     are removed, as those of `page` do. A test can end while the host still holds an answer back, so
     a route that waits for one is not waited for. */
  context: async ({ context, sessions: _outlivesTheContext }, use) => {
    await use(context);
    await context.unrouteAll({ behavior: "ignoreErrors" });
  },
});
