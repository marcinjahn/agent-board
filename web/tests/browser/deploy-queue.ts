import type { BrowserContext, Page, Route } from "@playwright/test";

import { BoardReplies, type BoardReply } from "./board-replies";
import type {
  DeployEntry,
  DeployFollowed,
  DeployHub,
  DeployOffer,
  DeploysReply,
  DeploysSummary,
} from "../../src/payloads";

type Sent = { path: string; body: unknown };

const REPOSITORY = "https://github.com/harbour/ferry-times";

export function pullUrl(number: number): string {
  return `${REPOSITORY}/pull/${number}`;
}

/** An entry that is queued and waits for nothing, but for what `fields` say. */
export function deployEntry(
  number: number,
  fields: Partial<DeployEntry> = {},
): DeployEntry {
  return {
    id: `ferry-${number}`,
    url: pullUrl(number),
    owner: "harbour",
    repo: "ferry-times",
    number,
    title: `Timetable ${number}`,
    order: number,
    state: "queued",
    requestedBy: "owner",
    requestedAt: "2026-03-02T09:00:00Z",
    signals: [],
    runs: [],
    lines: [],
    section: "under_way",
    can: [],
    ...fields,
  };
}

export function deployOffer(sid: string, number: number): DeployOffer {
  return {
    sid,
    item: `pr-${number}`,
    url: pullUrl(number),
    owner: "harbour",
    repo: "ferry-times",
    number,
    title: `Timetable ${number}`,
  };
}

/**
 * Answers in the server's place what the page asks about the deploys, and keeps what the page sends.
 * What a scene sets here is in every answer from then on.
 */
export class DeployQueue {
  hub: DeployHub = { state: "none", needing: 0, canStart: true };
  entries: DeployEntry[] = [];
  offers: DeployOffer[] = [];
  followed: DeployFollowed[] = [];
  /** Whether the server knows of a queue at all. */
  known = true;
  /** Why the queue cannot be read, or "". */
  unreadable = "";
  /** Why the server refuses what is sent, or "". */
  refusal = "";
  /** What keeps the server from starting a hub, or "". It queues a request all the same. */
  missing = "";
  /** Whether the host is away: what the page asks or sends then counts, and gets no answer. */
  away = false;
  /** How often the page has asked for the queue. */
  reads = 0;
  readonly sent: Sent[] = [];
  readonly #replies: BoardReplies;

  private constructor(replies: BoardReplies) {
    this.#replies = replies;
  }

  /** `change` is for what else of the board's reply the scene changes. A context is for a scene that
      opens several pages, or one that asks while it opens. */
  static async of(
    target: Page | BrowserContext,
    change: (reply: BoardReply) => void = () => {},
  ): Promise<DeployQueue> {
    const replies = await BoardReplies.of(target);
    const queue = new DeployQueue(replies);
    replies.change((reply) => {
      if (queue.known) reply.deploys = queue.#summary();
      else delete reply.deploys;
      change(reply);
    });
    await target.route(/\/api\/deploy(s|-requests)(\/|\?|$)/, (route) =>
      queue.#answer(route),
    );
    return queue;
  }

  /** Lets the page read the board again. Its clock has to be installed. */
  read(): Promise<void> {
    return this.#replies.read();
  }

  async #answer(route: Route): Promise<void> {
    const request = route.request();
    const { pathname } = new URL(request.url());
    const isRead = request.method() === "GET";
    if (isRead) this.reads++;
    else this.sent.push({ path: pathname, body: request.postDataJSON() });
    if (this.away) return route.abort();
    if (isRead) {
      await (this.unreadable
        ? route.fulfill({ status: 500, json: { error: this.unreadable } })
        : route.fulfill({ json: this.#reply() }));
      return;
    }
    if (this.refusal)
      await route.fulfill({ status: 409, json: { error: this.refusal } });
    else if (this.missing && pathname === "/api/deploy-requests")
      await route.fulfill({ status: 503, json: { error: this.missing } });
    else
      await route.fulfill({
        json: pathname.startsWith("/api/deploys/hub/")
          ? { hub: this.hub }
          : { entry: null },
      });
  }

  #reply(): DeploysReply {
    const { hub, entries, offers, followed } = this;
    const stamp = JSON.stringify([hub, entries, offers, followed]);
    return { stamp, hub, entries, offers, followed };
  }

  #summary(): DeploysSummary {
    const { stamp, hub, entries, offers } = this.#reply();
    const calls: DeploysSummary["calls"] = entries
      .filter(({ section }) => section === "waiting")
      .map(({ id, repo, number, waits }) => ({
        key: `${id}/${waits}`,
        kind: waits ?? "asks",
        id,
        repo,
        number: number ?? undefined,
      }));
    if (hub.toAccept)
      calls.push({ key: `accept/${hub.toAccept.sid}`, kind: "accept" });
    return {
      stamp,
      waiting: calls.length,
      underWay: entries.filter(({ section }) => section === "under_way").length,
      offered: offers.length,
      calls,
    };
  }
}
