/* A stand-in for one arbiter of the terminal size in the board server, and for the smaller rule the
   page has with it. The page says what it wants and shows what it is told; each relay sends the
   session host one size request at a time and goes by what the session host sends back. */

import { Follower, type Size } from "../../src/rules/terminal-size.ts";
import { sameSize } from "./terminal-size-model.ts";
import type {
  Fact,
  FactOwner,
  PageFrame,
  PagePort,
  PageRule,
  RelayPort,
  RelayRule,
  Rules,
  Want,
} from "./terminal-size-session.ts";

export const ANSWER_LIMIT_MS = 3000;

const ROOM_SETTLE_MS = 250;
const FOCUS_HOLD_MS = 300;
const BLUR_WAIT_MS = 1000;

class TodaysPage implements PageRule {
  private readonly follower: Follower;

  constructor(port: PagePort) {
    this.follower = new Follower(
      {
        measure: port.measure,
        current: port.current,
        send: (frame) => {
          port.send(
            frame.type === "fit"
              ? { type: "fit", size: { cols: frame.cols, rows: frame.rows } }
              : { type: "release" },
          );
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
  active = () => this.follower.active();
  owner = () => (this.follower.isResponder ? "you" : "not you");

  received(frame: PageFrame): void {
    if (frame.type === "reset") this.follower.resetApplied();
    else if (frame.type === "size") this.follower.sizeApplied();
    else if (frame.type === "responder") this.follower.responderApplied(frame.is);
  }
}

const passesOn: RelayRule = {
  asked: () => false,
  received() {},
  left() {},
  pageGone() {},
  closed() {},
};

export const TODAY: Rules = {
  page: (port) => new TodaysPage(port),
  oldPage: (port) => new TodaysPage(port),
  server: () => () => passesOn,
};

/* The page's part: it says what it wants and believes only what it is told. */
class AskingPage implements PageRule {
  private readonly port: PagePort;
  private isConnected = false;
  private catchingUp = true;
  private afterCatchUp = true;
  private isVisible = false;
  private hasFocus = false;
  private shownAt: "now" | "earlier" = "earlier";
  private settle: unknown = null;
  private focusTimer: unknown = null;
  private seq = 0;
  private sent: { want: Want; size: Size } | null = null;
  private fact: Fact | null = null;

  constructor(port: PagePort) {
    this.port = port;
  }

  active(): boolean {
    return this.isVisible && this.hasFocus;
  }

  owner(): FactOwner | "not you" {
    return this.fact?.owner ?? "not you";
  }

  isSettled(): boolean {
    const { fact } = this;
    if (!this.isConnected || this.catchingUp || this.settle !== null) return false;
    if (!this.sent || !fact || !this.isAnswered()) return false;
    if (!sameSize(fact.size, this.port.current())) return false;
    return fact.owner !== "you" || sameSize(fact.size, this.port.measure());
  }

  connected(): void {
    this.isConnected = true;
    this.catchingUp = true;
  }

  disconnected(): void {
    this.isConnected = false;
    this.catchingUp = true;
    this.sent = null;
    this.fact = null;
    this.stopSettling();
  }

  received(frame: PageFrame): void {
    if (frame.type === "reset") {
      this.catchingUp = true;
      this.stopSettling();
    } else if (frame.type === "responder" && this.catchingUp) {
      this.catchingUp = false;
      this.startSettling();
    } else if (frame.type === "fact") {
      if (!this.fact || frame.generation >= this.fact.generation) this.fact = frame;
    }
  }

  visible(is: boolean): void {
    if (is === this.isVisible) return;
    this.isVisible = is;
    if (!is) return this.ask("release");
    this.shownAt = "now";
    this.port.setTimeout(() => (this.shownAt = "earlier"), FOCUS_HOLD_MS);
    if (this.hasFocus) this.take();
  }

  focused(is: boolean): void {
    this.stopFocusTimer();
    if (is === this.hasFocus) return;
    const change = () => {
      this.focusTimer = null;
      this.hasFocus = is;
      if (!this.isVisible) return;
      if (is) this.take();
      else this.ask("release");
    };
    if (is && this.shownAt === "now") return change();
    this.focusTimer = this.port.setTimeout(change, is ? FOCUS_HOLD_MS : BLUR_WAIT_MS);
  }

  used(): void {
    this.stopFocusTimer();
    this.hasFocus = true;
    if (this.isVisible) this.take();
  }

  roomChanged(): void {
    if (!this.catchingUp && this.isConnected) this.startSettling();
  }

  /* Says nothing when the size is this page's already, or is being asked for. */
  private take(): void {
    const room = this.port.measure();
    if (this.sent && this.sent.want !== "release" && sameSize(this.sent.size, room)) {
      if (!this.isAnswered()) {
        if (this.sent.want === "take") return;
      } else if (this.fact?.owner === "you" && sameSize(this.fact.size, room)) return;
    }
    this.ask("take");
  }

  private ask(want: Want): void {
    if (!this.isConnected || this.catchingUp) return;
    if (this.settle !== null && !this.sent) return;
    this.seq += 1;
    this.sent = { want, size: this.port.measure() };
    this.port.send({ type: "want", want, seq: this.seq, size: this.sent.size });
  }

  private isAnswered(): boolean {
    return !!this.fact && this.fact.answered >= this.seq;
  }

  private startSettling(): void {
    this.stopSettling();
    this.settle = this.port.setTimeout(() => {
      this.settle = null;
      const first = this.afterCatchUp;
      this.afterCatchUp = false;
      if (!this.active()) {
        if (first) this.ask("release");
      } else if (first) this.ask("take");
      else if (!sameSize(this.sent?.size ?? null, this.port.measure())) this.ask("keep");
    }, ROOM_SETTLE_MS);
  }

  private stopSettling(): void {
    if (this.settle !== null) this.port.clearTimeout(this.settle);
    this.settle = null;
    if (this.catchingUp) this.afterCatchUp = true;
  }

  private stopFocusTimer(): void {
    if (this.focusTimer !== null) this.port.clearTimeout(this.focusTimer);
    this.focusTimer = null;
  }
}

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
  room: Size;
  seq: number;
};

type InFlight = {
  take: Size | null;
  confirmation: number;
  /* Whether the session host was seen to do it. */
  seen: boolean;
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
          !!this.inFlight?.take &&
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
      if (!this.confirms || this.inFlight.confirmed) {
        this.done = true;
        this.inFlight = null;
      }
    }
    this.pump();
  }

  left(): void {
    /* Even one that was granted is void: the owner went with the connection. */
    if (this.wish?.taking) this.wish.take = true;
    this.inFlight = null;
    this.done = false;
    this.port.withdraw();
    /* The page asks again once it is caught up. */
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
    const gives = this.wish !== null && !this.wish.active;
    const takes = this.inFlight ? this.inFlight.take !== null : this.responder;
    this.wish = null;
    this.stopLimit();
    /* The outcome of the request before it is of no interest any more. */
    if (gives && takes) this.port.request({ type: "release" });
  }

  closed(): void {
    this.stopLimit();
    this.register.remove(this);
  }

  tell(): void {
    if (this.catchingUp && this.answered === 0) return;
    const applied = this.wish !== null && this.isGranted(this.wish);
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
    if (wish.active) {
      if (wish.take || (this.responder && !sameSize(this.size, wish.room))) {
        wish.take = false;
        return this.request(wish.room);
      }
    } else if (this.responder) return this.request(null);
    if (this.answered === wish.seq) {
      /* The answer at the limit is followed by one with the outcome. */
      if (this.late && this.done) this.answer(wish.seq, false);
      return;
    }
    this.stopLimit();
    this.answer(wish.seq, this.unsure);
  }

  private answer(seq: number, late: boolean): void {
    this.answered = seq;
    this.late = late;
    if (this.wish && !late) this.wish.taking = false;
    this.tell();
  }

  private request(take: Size | null): void {
    /* Answered before anything the request does is read. */
    if (!this.confirms && !this.probed) {
      this.port.request({ type: "confirm", number: this.nextNumber() });
    }
    this.probed = true;
    const number = this.nextNumber();
    this.inFlight = {
      take,
      confirmation: number,
      seen: false,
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
    this.port.request(take ? { type: "take", size: take, number } : { type: "release", number });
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

  /* Whether what was asked for is so while nothing may ever come that says it was done: there is
     nothing to read when it was so before. */
  private isSoUnconfirmed(): boolean {
    return !this.confirms && !this.catchingUp && !!this.inFlight && this.isDone(this.inFlight);
  }

  private isDone({ take }: InFlight): boolean {
    return take ? this.responder && sameSize(this.size, take) : !this.responder;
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
        this.answer(this.wish.seq, !isKnown || !this.isGranted(this.wish));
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
  page: (port) => new AskingPage(port),
  oldPage: (port) => new TodaysPage(port),
  server: () => {
    const register = new SizeRegister();
    return (port) => new RelayArbiter(port, register);
  },
};
