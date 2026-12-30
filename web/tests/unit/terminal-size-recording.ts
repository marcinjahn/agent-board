/* Sessions of the model, written down so that the real arbiter, relay and session host can be given
   the same and are seen to do the same. */

import type { Size } from "../../src/rules/terminal-size.ts";
import { ARBITER } from "./terminal-size-arbiter.ts";
import {
  type Fact,
  failureOf,
  type HostEntry,
  type RelayRule,
  runSession,
  SESSION_SETUPS,
  type SessionScript,
  sessionScript,
  type SessionSetup,
  type SessionStep,
} from "./terminal-size-session.ts";

type Entry = Record<string, unknown>;

/* `relays` is what the arbiter of the session is given and what it does for it, `host` what the
   session host is given and whom it tells what. */
type Recording = {
  name: string;
  shell: boolean;
  relays: Entry[];
  host: Entry[];
};

const SMALL = 0;
const MIDDLE = 1;
const LARGE = 2;

const ONE_PAGE: SessionSetup = { name: "one page", pages: 1, start: "desktop" };
const TWO_PAGES: SessionSetup = { ...ONE_PAGE, name: "two pages", pages: 2 };
const SHELL: SessionSetup = { ...ONE_PAGE, name: "a shell", start: "nobody" };

const tap: SessionStep = { do: "used", page: 0, input: false };
const tapOther: SessionStep = { do: "used", page: 1, input: false };
const type: SessionStep = { do: "used", page: 0, input: true };
const show: SessionStep = { do: "visible", page: 0, on: true };
const hide: SessionStep = { do: "visible", page: 0, on: false };

type Settling = { name: string; setup: SessionSetup; rooms: number[]; steps: SessionStep[] };

/* Each step is through before the next one. */
const SETTLING: Settling[] = [
  {
    name: "a page takes the size, gets another room and is hidden",
    setup: ONE_PAGE,
    rooms: [LARGE],
    steps: [{ do: "room", page: 0, size: MIDDLE }, hide],
  },
  {
    name: "a key is typed beside a desktop terminal",
    setup: ONE_PAGE,
    rooms: [LARGE],
    steps: [hide, show, type],
  },
  {
    name: "a session has no owner and no desktop terminal",
    setup: SHELL,
    rooms: [LARGE],
    steps: [type, hide, type, show, type],
  },
  {
    name: "a desktop terminal attaches, takes the size, resizes and leaves",
    setup: ONE_PAGE,
    rooms: [LARGE],
    steps: [
      { do: "desktop", act: "join", desktop: 1 },
      { do: "desktop", act: "type", desktop: 1 },
      { do: "desktop", act: "resize", desktop: 1, size: MIDDLE },
      { do: "desktop", act: "leave", desktop: 1 },
    ],
  },
  {
    name: "the screen is sent again",
    setup: ONE_PAGE,
    rooms: [LARGE],
    steps: [{ do: "resend", page: 0 }],
  },
  {
    name: "two pages take the size from each other",
    setup: TWO_PAGES,
    rooms: [LARGE, MIDDLE],
    steps: [tap, tapOther, tap, hide],
  },
  {
    name: "a page that was loaded earlier takes the size, releases it and takes it again",
    setup: { ...TWO_PAGES, oldPage: true },
    rooms: [LARGE, MIDDLE],
    steps: [
      tapOther,
      { do: "visible", page: 1, on: false },
      { do: "visible", page: 1, on: true },
      tapOther,
    ],
  },
  {
    name: "a page goes",
    setup: TWO_PAGES,
    rooms: [LARGE, MIDDLE],
    steps: [tap, { do: "drop", page: 0, noticed: true, back: false }],
  },
  {
    name: "the connection to the session host is lost",
    setup: TWO_PAGES,
    rooms: [LARGE, MIDDLE],
    steps: [tap, { do: "lose", page: 0 }],
  },
];

/* With everything crossing on its way: the first seeds of each setup. */
const CROSSING: [setup: string, seeds: number][] = [
  ["pages", 2],
  ["shell", 2],
  ["alone", 3],
  ["rejoin", 3],
  ["return", 3],
  ["lost", 3],
  ["restart", 1],
  ["all", 5],
  ["allshell", 5],
  ["mute", 3],
  ["claims", 3],
];

/* Single seeds, with the sizes they were found with. */
const SEEDS: [setup: string, seed: number][] = [
  ["alone", 14601],
  ["allshell", 47705],
  ["oldpage", 1085996],
  ["oldpage", 2339081],
  ["oldframes", 343],
];

function flat<T extends object>(message: T): Entry {
  const { size, ...rest } = message as { size?: Size };
  return { ...rest, ...size };
}

function onTheWire(fact: Fact): Entry {
  const { generation, owner, size, answered, applied, late } = fact;
  const outcome = applied ? "applied" : late ? "notYet" : "refused";
  return { type: "sizeFact", generation, owner, ...size, answered, outcome };
}

class Recorder {
  readonly relays: Entry[] = [];
  readonly host: Entry[] = [];
  private relay = 0;

  readonly rules = {
    ...ARBITER,
    server: () => {
      if (this.relay > 0) this.relays.push({ event: "restarted" });
      const server = ARBITER.server();
      return (port: Parameters<typeof server>[0]) => this.record(server, port);
    },
  };

  readonly observe = (entry: HostEntry): void => {
    if ("told" in entry) {
      const { viewer, told } = entry;
      (this.host.at(-1)!.tells as Entry[]).push({ viewer, frame: flat(told) });
    } else if ("handles" in entry) {
      const { viewer, handles, kind } = entry;
      const { number: _, ...request } = flat(handles);
      if (request.type === "open") request.kind = kind;
      this.host.push({ event: "handles", viewer, request, tells: [] });
    } else {
      const event = "lost" in entry ? "lost" : "resent";
      this.host.push({ event, viewer: entry.viewer, tells: [] });
    }
  };

  private record(
    server: ReturnType<typeof ARBITER.server>,
    port: Parameters<ReturnType<typeof ARBITER.server>>[0],
  ): RelayRule {
    this.relay += 1;
    const relay = this.relay;
    const happens = (event: string, more?: Entry) => {
      this.relays.push({ event, relay, at: port.now(), ...more, does: [] });
    };
    const does = (entry: Entry) => (this.relays.at(-1)!.does as Entry[]).push({ relay, ...entry });
    const rule = server({
      ...port,
      request: (request) => {
        does({ request: flat(request) });
        port.request(request);
      },
      withdraw: () => {
        does({ withdraw: true });
        port.withdraw();
      },
      show: (fact) => {
        does({ show: onTheWire(fact) });
        port.show(fact);
      },
      setTimeout: (callback, ms) =>
        port.setTimeout(() => {
          happens("limit");
          callback();
        }, ms),
    });
    return {
      asked: (message) => {
        if (message.type === "want") {
          const { type: _, ...asked } = flat(message);
          happens("asked", { asked });
        } else happens("passedOn", { message: flat(message) });
        return rule.asked(message);
      },
      received: (frame) => {
        happens("read", { frame: flat(frame) });
        rule.received(frame);
      },
      written: (number) => {
        happens("written", { number });
        rule.written(number);
      },
      left: () => {
        happens("left");
        rule.left();
      },
      pageGone: () => {
        happens("pageGone");
        rule.pageGone();
      },
      closed: () => {
        happens("closed");
        rule.closed();
      },
    };
  }
}

function record(
  name: string,
  setup: SessionSetup,
  script: SessionScript,
  isComparable = !setup.host,
): Recording {
  const { rules, observe, relays, host } = new Recorder();
  const failure = failureOf(runSession(rules, setup, script, undefined, observe));
  if (failure) throw new Error(`${name}: ${failure}`);
  return { name, shell: setup.start === "nobody", relays, host: isComparable ? host : [] };
}

/* The real session host confirms, and its terminals start at the smallest size: one that differs
   has nothing to be compared with. */
export function recordings(): Recording[] {
  const settle: SessionStep = { do: "settle", timePasses: true };
  const settling = SETTLING.map(({ name, setup, rooms, steps }) =>
    record(name, setup, {
      seed: 1,
      size: SMALL,
      rooms,
      desktops: [SMALL, SMALL],
      steps: [settle, ...steps.flatMap((step) => [step, settle])],
    }),
  );
  const crossing = CROSSING.flatMap(([key, seeds]) => {
    const setup = SESSION_SETUPS.get(key)!;
    return Array.from({ length: seeds }, (_, at) => {
      const script = sessionScript(at + 1, setup);
      const desktops = [SMALL, script.desktops[1]];
      return record(`${key} ${at + 1}`, setup, { ...script, size: SMALL, desktops });
    });
  });
  const single = SEEDS.map(([key, seed]) => {
    const setup = SESSION_SETUPS.get(key)!;
    return record(`${key} ${seed}`, setup, sessionScript(seed, setup), false);
  });
  return [...settling, ...crossing, ...single];
}

/* One event a line. */
export function asText(sessions: Recording[]): string {
  const list = (entries: Entry[]) =>
    entries.length
      ? `[\n${entries.map((entry) => `      ${JSON.stringify(entry)}`).join(",\n")}\n    ]`
      : "[]";
  const texts = sessions.map(
    ({ name, shell, relays, host }) =>
      `  {\n    "name": ${JSON.stringify(name)},\n    "shell": ${shell},\n` +
      `    "relays": ${list(relays)},\n    "host": ${list(host)}\n  }`,
  );
  return `[\n${texts.join(",\n")}\n]\n`;
}
