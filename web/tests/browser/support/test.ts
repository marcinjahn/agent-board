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
import { ScriptedTerminal } from "./scripted-terminal";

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

/** The sessions of one test, the only ones on the board while it runs. */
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

type TestFixtures = {
  /** Opens a page on a device of its own, next to the test's `page`. */
  openPage: (device: BrowserContextOptions) => Promise<Page>;
  sessions: TestSessions;
  terminal: ScriptedTerminal;
  faults: void;
};

type WorkerFixtures = {
  board: Board;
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

  openPage: async ({ browser, board, sessions: _outlivesThePages }, use) => {
    const opened: { page: Page; faults: string[] }[] = [];
    await use(async (device) => {
      const context = await browser.newContext({
        ...device,
        baseURL: board.address,
      });
      const faults = await watchForFaults(context, board.address);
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

  terminal: [
    async ({ context }, use) => {
      const terminal = new ScriptedTerminal();
      await terminal.attach(context);
      await use(terminal);
    },
    { auto: true },
  ],

  faults: [
    async ({ context, board }, use) => {
      const faults = await watchForFaults(context, board.address);
      await use();
      expect(faults, "what no page may do").toEqual([]);
    },
    { auto: true },
  ],
});
