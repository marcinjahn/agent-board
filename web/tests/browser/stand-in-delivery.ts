import type { Page } from "@playwright/test";

import { BoardReplies, changeSession } from "./board-replies";

type Listed = {
  id: string;
  state: "sending" | "delivered" | "failed" | "unconfirmed";
  error?: string;
};

/** Stands in for the server's delivery of messages to one session, which takes them. */
export class StandInDelivery {
  /** The messages that came, in their order. */
  readonly texts: string[] = [];
  /** Why the next messages are refused, or null while they are taken. */
  refusal: string | null = null;
  /** What the server says of the session, which has no messages once it has ended. */
  #session: () => Record<string, unknown> = () => ({
    takesMessages: true,
    images: true,
    messages: this.#listed,
  });
  #listed: Listed[] = [];
  readonly #replies: BoardReplies;

  private constructor(replies: BoardReplies) {
    this.#replies = replies;
  }

  /** To be called before the page is opened. */
  static async to(page: Page, sid: string): Promise<StandInDelivery> {
    const replies = await BoardReplies.of(page);
    const delivery = new StandInDelivery(replies);
    replies.change((reply) => changeSession(reply, sid, delivery.#session()));
    await page.route("**/api/sessions/*/messages", async (route) => {
      const { text } = route.request().postDataJSON() as { text: string };
      const id = `m-${delivery.texts.push(text)}`;
      if (delivery.refusal !== null) {
        await route.fulfill({ status: 409, json: { error: delivery.refusal } });
        return;
      }
      delivery.#listed.push({ id, state: "sending" });
      await route.fulfill({ json: { id } });
    });
    return delivery;
  }

  /** Has the page read that the last message is now in `state`. */
  async becomes(state: Listed["state"]): Promise<void> {
    this.#listed.at(-1)!.state = state;
    await this.#replies.read();
  }

  /** Has the page read a board that knows none of the messages, as after a restart. */
  async forgets(): Promise<void> {
    this.#listed = [];
    await this.#replies.read();
  }

  /** Has the page read that the session takes no messages. */
  async stopsTaking(): Promise<void> {
    this.#session = () => ({ takesMessages: false });
    await this.#replies.read();
  }

  /** Has the page read that the session is being ended. */
  async startsEnding(): Promise<void> {
    const before = this.#session;
    this.#session = () => ({ ...before(), ending: { state: "ending" } });
    await this.#replies.read();
  }

  /** Has the page read that the session has ended. */
  async endsSession(): Promise<void> {
    this.#session = () => ({ live: false, controllable: false });
    await this.#replies.read();
  }
}
