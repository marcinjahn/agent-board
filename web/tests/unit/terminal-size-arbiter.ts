/* The page's rule and a stand-in for the one arbiter of the terminal size in the board server. The
   page says what it wants and shows what it is told; each relay sends the session host one size
   request at a time and goes by what the session host sends back. */

import {
  Follower,
  type FollowerOptions,
  type FollowerPage,
  type Size,
  type SizeFrame,
} from "../../src/rules/terminal-size.ts";
import { sameSize } from "./terminal-size-model.ts";
import { OldFollower, type OldSizeFrame } from "./terminal-size-old-page.ts";
import type {
  Fact,
  FactOwner,
  PageFrame,
  PagePort,
  PageRule,
  RelayPort,
  RelayRule,
  Rules,
} from "./terminal-size-session.ts";

export const ANSWER_LIMIT_MS = 3000;

type NumberedRelease = Omit<Extract<SizeFrame, { type: "wantSize" }>, "want"> & { want: "release" };

type SentFrame = SizeFrame | OldSizeFrame | NumberedRelease;

/* What the page's own rule and that of a page loaded earlier have in common. */
type PageSizeRule = Pick<
  Follower,
  | "connected"
  | "disconnected"
  | "visible"
  | "focused"
  | "used"
  | "roomChanged"
  | "isSettled"
  | "isResponder"
  | "resetApplied"
  | "sizeApplied"
  | "responderApplied"
>;

type ModelPagePort = Omit<FollowerPage, "send" | "measure" | "current"> & {
  measure(): Size;
  current(): Size;
  send(frame: SentFrame): boolean;
};

/* A page of the model that goes by `Rule`, the page's own or that of a page loaded earlier. */
class ModelPage<T extends PageSizeRule> implements PageRule {
  protected readonly follower: T;

  constructor(
    Rule: new (page: ModelPagePort, options: FollowerOptions) => T,
    port: PagePort,
  ) {
    this.follower = new Rule(
      {
        measure: port.measure,
        current: port.current,
        send: (frame) => {
          if (frame.type === "release") port.send(frame);
          else {
            const size = { cols: frame.cols, rows: frame.rows };
            if (frame.type === "fit") port.send({ type: "fit", size });
            else port.send({ type: "want", want: frame.want, seq: frame.seq, size });
          }
          return true;
        },
      },
      {
        visible: false,
        focused: false,
        setTimeout: port.setTimeout,
        clearTimeout: port.clearTimeout,
      },
    );
  }

  connected = () => this.follower.connected();
  disconnected = () => this.follower.disconnected();
  visible = (is: boolean) => this.follower.visible(is);
  focused = (is: boolean) => this.follower.focused(is);
  used = () => this.follower.used();
  roomChanged = () => this.follower.roomChanged();
  isSettled = () => this.follower.isSettled();

  owner(): FactOwner | "not you" {
    return this.follower.isResponder ? "you" : "not you";
  }

  received(frame: PageFrame): void {
    if (frame.type === "reset") this.follower.resetApplied();
    else if (frame.type === "size") this.follower.sizeApplied();
    else if (frame.type === "responder") this.follower.responderApplied(frame.is);
  }
}

/* The rule of a page loaded before pages kept the size: it numbers its requests as they do, gives
   the size up when it is left, and follows its room only while it is used. */
class GivingUpFollower extends Follower {
  private readonly port: ModelPagePort;

  constructor(page: ModelPagePort, options: FollowerOptions) {
    super(page, options);
    this.port = page;
  }

  visible(isVisible: boolean) {
    const wasActive = this.active();
    super.visible(isVisible);
    if (wasActive && !this.active()) this.giveUp();
  }

  focused(hasFocus: boolean) {
    const wasActive = this.active();
    super.focused(hasFocus);
    if (wasActive && !this.active()) this.giveUp();
  }

  keepAsOwner() {
    if (!this.asked) this.giveUp();
  }

  followRoom() {}

  private giveUp() {
    if (!this.fact || this.catchingUp || this.firstRequestDue) return;
    const size = this.port.measure();
    this.seq += 1;
    this.port.send({ type: "wantSize", want: "release", seq: this.seq, ...size });
    this.asked = { want: "keep", size };
  }
}

class ToldPage extends ModelPage<Follower> {

  owner(): FactOwner | "not you" {
    return this.follower.fact?.owner ?? super.owner();
  }

  received(frame: PageFrame): void {
    if (frame.type !== "fact") return super.received(frame);
    const { generation, owner, size, answered, applied, late } = frame;
    this.follower.factApplied({
      generation,
      owner,
      cols: size.cols,
      rows: size.rows,
      answered,
      outcome: applied ? "applied" : late ? "notYet" : "refused",
    });
  }
}

const passesOn: RelayRule = {
  asked: () => false,
  received() {},
  written() {},
  left() {},
  pageGone() {},
  closed() {},
};

const page: Rules["page"] = (port) => new ToldPage(Follower, port);
const oldPage: Rules["page"] = (port) => new ModelPage(OldFollower, port);

/* A server without the arbiter: it passes `fit` and `release` on and tells no facts. */
export const TELLS_NOTHING: Rules = { page, oldPage, server: () => () => passesOn };

/* What the relays of one session know together. Each relay reads its own connection, and nothing
   orders what two of them read. So the owner is the last relay told that it is, among those not
   told otherwise since, and the size is the one its connection has. While no page owns the size it
   is the last one read on a connection that is still open: only those are sure to be sent every
   size. */
class SizeRegister {
  generation = 0;
  private readonly owners: RelayArbiter[] = [];
  private readonly relays = new Set<RelayArbiter>();
  /* Those with an open connection, the one that read a size last at the end. */
  private readonly sized: RelayArbiter[] = [];
  private shown: Size | null = null;

  add(relay: RelayArbiter): void {
    this.relays.add(relay);
  }

  remove(relay: RelayArbiter): void {
    this.relays.delete(relay);
    this.disconnected(relay);
    this.owns(relay, false);
  }

  private get size(): Size | null {
    return (this.owners.at(-1) ?? this.sized.at(-1))?.size ?? this.shown;
  }

  owns(relay: RelayArbiter, is: boolean): void {
    const before = this.owners.at(-1);
    const at = this.owners.indexOf(relay);
    if (is && at < 0) this.owners.push(relay);
    if (!is && at >= 0) this.owners.splice(at, 1);
    if (this.owners.at(-1) !== before) this.changed();
  }

  sizeRead(relay: RelayArbiter): void {
    this.forget(relay);
    this.sized.push(relay);
    this.changedIfSized();
  }

  disconnected(relay: RelayArbiter): void {
    this.forget(relay);
    this.changedIfSized();
  }

  factFor(relay: RelayArbiter, answer: Pick<Fact, "answered" | "applied" | "late">): Fact | null {
    const owner = this.owners.at(-1);
    const { size } = this;
    if (!size) return null;
    return {
      type: "fact",
      generation: this.generation,
      owner: owner === relay ? "you" : owner ? "page" : "none",
      size,
      ...answer,
    };
  }

  private forget(relay: RelayArbiter): void {
    const at = this.sized.indexOf(relay);
    if (at >= 0) this.sized.splice(at, 1);
  }

  private changedIfSized(): void {
    if (this.size && !sameSize(this.size, this.shown)) this.changed();
  }

  private changed(): void {
    this.generation += 1;
    this.shown = this.size;
    for (const relay of this.relays) relay.tell();
  }
}

/* What the page wants, by its latest request. */
type Wish = {
  active: boolean;
  /* Whether it asked to become the owner and has no final answer yet. */
  taking: boolean;
  /* Whether the session host is still to be asked for that. */
  take: boolean;
  /* Whether a request for it was written. */
  written: boolean;
  room: Size;
  seq: number;
};

type InFlight = {
  take: Size;
  confirmation: number;
  /* Whether it was written: until then, what is read comes from something else. */
  written: boolean;
  /* Whether the session host was seen to do it. */
  seen: boolean;
  /* Whether anything read since it was made showed it to be so. */
  shown: boolean;
  /* Whether it was so already when it was sent, by frames that say nothing for sure because the
     outcome of the request before is unknown. */
  soBefore: boolean;
  /* Whether everything was sent again since, perhaps from before the session host did it. */
  resent: boolean;
  /* Whether it is confirmed while what it did is still to be sent again. */
  confirmed: boolean;
  /* Whether the limit passed before the session host was known to confirm: the next request need
     not wait for this one, whose outcome still counts. */
  overdue: boolean;
};

/* The arbiter's part for one page connection. */
class RelayArbiter implements RelayRule {
  private readonly port: RelayPort;
  private readonly register: SizeRegister;
  private responder = false;
  /* Whether it is the owner now and the size it asked for is still to be read. */
  private gaining = false;
  size: Size | null = null;
  private catchingUp = true;
  private wish: Wish | null = null;
  private inFlight: InFlight | null = null;
  private asks = 0;
  /* Whether the session host is sure to answer ConfirmHandled: only a shell's always did, whatever
     another says about itself, so of those it counts what this connection has shown. */
  private confirms = false;
  /* Whether this connection was asked for a confirmation yet. */
  private probed = false;
  private answered = 0;
  private late = false;
  /* Whether it is known what the session host did about the last thing it was asked for. */
  private done = false;
  /* Whether the latest request may have been granted by frames that are still to be sent again. */
  private unsure = false;
  private limit: unknown = null;

  constructor(port: RelayPort, register: SizeRegister) {
    this.port = port;
    this.register = register;
    register.add(this);
  }

  asked(message: Parameters<RelayRule["asked"]>[0]): boolean {
    if (message.type !== "want") return false;
    /* A later request does not put off the answer that an earlier one waits for. */
    if (!this.wish || this.answered === this.wish.seq) this.startLimit();
    const active = message.want !== "release";
    const takes = message.want === "take";
    this.wish = {
      active,
      taking: takes || (active && !!this.wish?.taking),
      take: takes || (active && !!this.wish?.take),
      written: false,
      room: message.size,
      seq: message.seq,
    };
    this.pump();
    return true;
  }

  received(frame: Parameters<RelayRule["received"]>[0]): void {
    switch (frame.type) {
      case "info":
        this.confirms = frame.shell;
        this.catchingUp = true;
        return;
      case "resync":
        this.catchingUp = true;
        return;
      case "size":
        this.size = frame.size;
        this.gained();
        this.register.sizeRead(this);
        break;
      case "responder":
        this.responder = frame.is;
        /* The size follows, at the latest with the request that is under way, so the two are told
           as one change. Without confirmations that request may never be done. */
        this.gaining =
          frame.is &&
          this.confirms &&
          !this.catchingUp &&
          !!this.inFlight &&
          !sameSize(this.inFlight.take, this.size);
        if (!this.gaining) this.register.owns(this, frame.is);
        if (this.catchingUp) this.caughtUp();
        break;
      case "handled":
        this.confirms = true;
        if (this.inFlight && this.inFlight.confirmation <= frame.number) {
          const { seen, resent, soBefore } = this.inFlight;
          if (seen || resent || soBefore) {
            this.unsure = !seen && resent;
            this.done = !this.unsure;
            this.inFlight = null;
          } else this.inFlight.confirmed = true;
        }
        break;
      default:
        return;
    }
    if (this.catchingUp) return;
    if (this.inFlight && this.isDone(this.inFlight)) {
      this.inFlight.seen = true;
      this.inFlight.shown = true;
      if (this.confirms ? this.inFlight.confirmed : this.inFlight.written) {
        this.done = true;
        this.inFlight = null;
      }
    }
    this.pump();
  }

  written(number: number): void {
    const { inFlight, wish } = this;
    if (inFlight?.confirmation !== number) return;
    inFlight.written = true;
    if (wish && !wish.take && sameSize(wish.room, inFlight.take)) wish.written = true;
    /* Nothing more may come that says it was done. */
    if (this.confirms || this.catchingUp || !this.isDone(inFlight)) return;
    if (!inFlight.shown && !inFlight.overdue) return;
    this.done = true;
    this.inFlight = null;
    this.pump();
  }

  left(): void {
    if (this.wish) {
      /* Even a take that was granted is void: the owner went with the connection. */
      this.wish.take ||= this.wish.taking;
      this.wish.written = false;
    }
    this.inFlight = null;
    this.done = false;
    this.port.withdraw();
    /* A page in use asks again once it is caught up. */
    this.late = true;
    this.confirms = false;
    this.probed = false;
    this.catchingUp = true;
    this.responder = false;
    this.gaining = false;
    this.register.disconnected(this);
    this.register.owns(this, false);
  }

  pageGone(): void {
    this.wish = null;
    this.stopLimit();
  }

  closed(): void {
    this.stopLimit();
    this.register.remove(this);
  }

  tell(): void {
    if (this.catchingUp && this.answered === 0) return;
    const applied =
      this.wish !== null && this.isGranted(this.wish) && !(this.late && this.isStillToBeWritten());
    const fact = this.register.factFor(this, { answered: this.answered, applied, late: this.late });
    if (fact) this.port.show(fact);
  }

  private gained(): void {
    if (!this.gaining) return;
    this.gaining = false;
    this.register.owns(this, true);
  }

  private caughtUp(): void {
    this.catchingUp = false;
    if (this.inFlight?.confirmed) {
      this.done = true;
      this.inFlight = null;
    } else if (this.inFlight) this.inFlight.resent = true;
    this.tell();
  }

  /* One request at a time, and only for what is not so already. */
  private pump(): void {
    const { wish } = this;
    if (!wish || this.catchingUp || this.isWaiting()) return;
    const follows = wish.active && this.responder && !sameSize(this.size, wish.room);
    if (wish.take || follows) {
      wish.take = false;
      return this.request(wish.room);
    }
    /* The session host is asked for nothing on a release, so its outcome is always known. */
    if (this.answered === wish.seq) {
      /* The answer at the limit is followed by one with the outcome. */
      if (this.late && (this.done || !wish.active)) this.answer(wish.seq, false);
      return;
    }
    this.stopLimit();
    this.answer(wish.seq, wish.active && (this.unsure || this.isStillToBeWritten()));
  }

  private answer(seq: number, late: boolean): void {
    this.answered = seq;
    this.late = late;
    if (this.wish && !late) this.wish.taking = false;
    this.tell();
  }

  private request(take: Size): void {
    /* Answered before anything the request does is read. */
    if (!this.confirms && !this.probed) {
      this.port.request({ type: "confirm", number: this.nextNumber() });
    }
    this.probed = true;
    const number = this.nextNumber();
    this.inFlight = {
      take,
      confirmation: number,
      written: false,
      seen: false,
      shown: false,
      soBefore: false,
      resent: false,
      confirmed: false,
      overdue: false,
    };
    /* What the previous request left unknown says nothing about this one. */
    const isSo = this.isDone(this.inFlight);
    this.inFlight.seen = isSo && !this.unsure;
    this.inFlight.soBefore = isSo && this.unsure;
    this.unsure = false;
    this.done = false;
    this.port.request({ type: "take", size: take, number });
    this.port.request({ type: "confirm", number });
    if (this.limit === null && !this.confirms) this.startLimit();
  }

  private nextNumber(): number {
    this.asks += 1;
    return this.asks;
  }

  private isWaiting(): boolean {
    return !!this.inFlight && (this.confirms || !this.inFlight.overdue);
  }

  /* Whether the session host was not even sent what the page wants. What is so already may be the
     doing of something else until then. */
  private isStillToBeWritten(): boolean {
    if (!this.wish || this.wish.written) return false;
    return this.wish.take || (!!this.inFlight && !this.inFlight.written);
  }

  /* Whether what was asked for is so while nothing may ever come that says it was done: there is
     nothing to read when it was so before. */
  private isSoUnconfirmed(): boolean {
    const { inFlight } = this;
    if (this.confirms || this.catchingUp || !inFlight?.written) return false;
    return this.isDone(inFlight);
  }

  private isDone({ take }: InFlight): boolean {
    return this.responder && sameSize(this.size, take);
  }

  private isGranted({ active, room }: { active: boolean; room: Size }): boolean {
    return active ? this.responder && sameSize(this.size, room) : !this.responder;
  }

  private startLimit(): void {
    this.stopLimit();
    this.limit = this.port.setTimeout(() => {
      this.limit = null;
      const isKnown = this.isSoUnconfirmed();
      if (isKnown) {
        this.done = true;
        this.inFlight = null;
      }
      if (this.wish && this.answered !== this.wish.seq) {
        const isOver = isKnown && !this.isStillToBeWritten() && this.isGranted(this.wish);
        this.answer(this.wish.seq, !isOver);
      }
      /* It may never be confirmed. */
      if (this.confirms) return;
      if (this.inFlight) this.inFlight.overdue = true;
      this.pump();
    }, ANSWER_LIMIT_MS);
  }

  private stopLimit(): void {
    if (this.limit !== null) this.port.clearTimeout(this.limit);
    this.limit = null;
  }
}

export const ARBITER: Rules = {
  page,
  oldPage,
  server: () => {
    const register = new SizeRegister();
    return (port) => new RelayArbiter(port, register);
  },
};

/* The same server, with pages that were loaded before pages kept the size. */
export const PAGES_GIVE_UP: Rules = {
  ...ARBITER,
  page: (port) => new ToldPage(GivingUpFollower, port),
};
