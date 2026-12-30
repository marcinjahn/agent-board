import type { Page } from "@playwright/test";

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
 * cannot do because no program runs behind it: end, or go on under another id.
 */
export class BoardReplies {
  readonly #page: Page;
  #change: Change = () => {};

  private constructor(page: Page) {
    this.#page = page;
  }

  static async of(page: Page): Promise<BoardReplies> {
    const replies = new BoardReplies(page);
    await page.route(/\/api\/board(?:\?|$)/, async (route) => {
      const response = await route.fetch();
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

  /** Moves the clock to the page's next reading of the board and waits for its answer. */
  async read(): Promise<void> {
    const answered = this.#page.waitForResponse(/\/api\/board(?:\?|$)/);
    await this.#page.clock.runFor(2000);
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
