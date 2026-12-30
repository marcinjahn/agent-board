import type { BrowserContext, Page } from "@playwright/test";

import type { DeploysSummary } from "../../src/payloads";

/** The parts of the board's reply these scenes change. */
export type BoardReply = {
  sessions: { id: string; [field: string]: unknown }[];
  moved: Record<string, string>;
  deploys?: DeploysSummary;
};

type Change = (reply: BoardReply) => void;

/**
 * Stands between the page and the server's answers about the board, for what a seeded session
 * cannot do because no program runs behind it: end, or go on under another id. A server that gives no
 * answer gives the page none either.
 */
export class BoardReplies {
  readonly #page: () => Page;
  #change: Change = () => {};

  private constructor(page: () => Page) {
    this.#page = page;
  }

  /** With a context it is for every page of it, also for what a page asks while it opens. */
  static async of(target: Page | BrowserContext): Promise<BoardReplies> {
    const replies = new BoardReplies(() =>
      "pages" in target ? target.pages().at(-1)! : target,
    );
    await target.route(/\/api\/board(?:\?|$)/, async (route) => {
      const response = await route.fetch().catch(() => null);
      if (!response) return route.abort();
      const reply = (await response.json()) as BoardReply;
      replies.#change(reply);
      await route.fulfill({ response, json: reply });
    });
    return replies;
  }

  /** Changes every reply from now on, in place of the change before. */
  change(change: Change): void {
    this.#change = change;
  }

  /** Moves the clock to the next reading of the board and waits for its answer. In a context it is the
      page opened last that reads. */
  async read(): Promise<void> {
    const page = this.#page();
    const answered = page.waitForResponse(/\/api\/board(?:\?|$)/);
    await page.clock.runFor(2000);
    await (await answered).finished();
  }
}

/** Answers from now on what can be done with one session, or, with null, like a server that knows no
    session controls. */
export async function answerControls(
  page: Page,
  sid: string,
  controls: Record<string, unknown> | null,
): Promise<void> {
  await page.route("**/api/session-controls", (route) =>
    controls
      ? route.fulfill({ json: { sessions: { [sid]: controls } } })
      : route.fulfill({ status: 404, json: { error: "not found" } }),
  );
}

/** Changes the fields of one session in a reply. */
export function changeSession(
  reply: BoardReply,
  sid: string,
  fields: Record<string, unknown>,
): void {
  const session = reply.sessions.find(({ id }) => id === sid);
  if (!session)
    throw new Error(`The board's reply lists no session with the id ${sid}.`);
  Object.assign(session, fields);
}
