import assert from "node:assert";
import fs from "node:fs";
import path from "node:path";
import { test } from "vitest";

import * as MirroredItems from "../../src/rules/mirrored-items.ts";
import * as NotificationRules from "../../src/rules/notification-rules.ts";
import type {
  DeployCall,
  DeploysSummary,
  Session,
} from "../../src/payloads.ts";
import type {
  Notice,
  NoticeRecord,
  NoticeSession,
  ShownNotice,
} from "../../src/rules/notification-rules.ts";
import type { Switches } from "../../src/rules/push-rules.ts";

/* Sessions as the board's payload has them, with their notices. The server's tests read them too. */
const CASES = path.join(import.meta.dirname, "..", "fixtures", "notices");

const POLL_MS = 2000;
const SETTLE_MS = POLL_MS + 1000;
const FETCH_MS = 10;
const START = 1_000_000;
const BOTH = { needsYou: true, turnEnded: true };
const NEEDS_YOU = { needsYou: true };
const TURN_ENDED = { turnEnded: true };
const REPORTS = { reports: true };

const T1 = "2026-03-01T10:00:00.000Z";
const T2 = "2026-03-01T10:05:00.000Z";

type Browser = {
  switches: Partial<Switches>;
  record: NoticeRecord;
  now: number;
};

/* The browser's storage may hold a record with other values than times. */
function malformedRecord(record: unknown): NoticeRecord {
  return record as NoticeRecord;
}

function session(overrides?: Partial<NoticeSession>): NoticeSession {
  return {
    id: "s1",
    title: "One",
    items: [],
    reports: [],
    mirrored: [],
    ...overrides,
  };
}

function item(id: string, title?: string) {
  return {
    id,
    of: "decision" as const,
    detail: title === undefined ? "Item " + id : title,
  };
}

function report(id: string) {
  return { ...item(id), of: "report" as const };
}

function blocked(
  since: string,
  mirrored: unknown[],
  overrides?: Partial<NoticeSession>,
) {
  return session({
    derivedState: { state: "blocked", reason: "permission", since },
    mirrored: MirroredItems.open({ mirroredItems: mirrored }, false).map(
      (one) => ({ id: one.id, ...MirroredItems.asked(one) }),
    ),
    ...overrides,
  });
}

function turn(
  reason: string,
  since: string,
  overrides?: Partial<NoticeSession>,
) {
  return session({
    derivedState: { state: "your_turn", reason, since },
    ...overrides,
  });
}

function working(overrides?: Partial<NoticeSession>) {
  return session({
    derivedState: { state: "working", reason: "tool", since: T1 },
    ...overrides,
  });
}

function prompt(id: string, description: string) {
  return { id, kind: "permission", tool: "Bash", description };
}

/* What the tabs of one browser share. */
function browser(switches: Partial<Switches>, record?: NoticeRecord): Browser {
  return { switches, record: record || {}, now: START };
}

/* A tab as the page drives the rules: it keeps its previous notices and the waiting ones. */
class Tab {
  shared: Browser;
  hidden: boolean;
  previous: Notice[] | null;
  waiting: Notice[];

  constructor(shared: Browser, hidden: boolean) {
    this.shared = shared;
    this.hidden = hidden;
    this.previous = null;
    this.waiting = [];
  }

  write(record: NoticeRecord | null) {
    if (record) this.shared.record = JSON.parse(JSON.stringify(record));
  }

  kinds() {
    return NotificationRules.kindsOn(this.shared.switches);
  }

  poll(...sessions: NoticeSession[]) {
    return this.pollNotices(NotificationRules.notices(sessions));
  }

  pollNotices(current: Notice[]) {
    const step = NotificationRules.poll({
      previous: this.previous,
      current,
      record: this.shared.record,
      kinds: this.kinds(),
      hidden: this.hidden,
      startedAt: this.shared.now,
      now: this.shared.now + FETCH_MS,
    });
    this.previous = current;
    this.write(step.record);
    this.waiting = step.settle;
    this.shared.now += POLL_MS;
    return step;
  }

  settle() {
    this.shared.now += SETTLE_MS - POLL_MS;
    const step = NotificationRules.settle({
      waiting: this.waiting,
      current: this.previous!,
      record: this.shared.record,
      kinds: this.kinds(),
      hidden: this.hidden,
      now: this.shared.now,
    });
    this.waiting = [];
    this.write(step.record);
    return step.raise.map(NotificationRules.shown);
  }

  /* Polls the same board twice, the second time standing for the poll within the settle time. */
  see(...sessions: NoticeSession[]) {
    return this.seeNotices(NotificationRules.notices(sessions));
  }

  seeCalls(...calls: DeployCall[]) {
    return this.seeNotices(NotificationRules.noticesOfDeploys(calls));
  }

  seeNotices(current: Notice[]) {
    this.pollNotices(current);
    const waiting = this.waiting;
    this.pollNotices(current);
    assert.deepStrictEqual(this.waiting, []);
    this.waiting = waiting;
    return this.settle();
  }
}

function hiddenTab(switches: Partial<Switches>, record?: NoticeRecord) {
  return new Tab(browser(switches, record), true);
}

/* The heading and body of every notification raised. */
function words(raised: ShownNotice[]) {
  return raised.map((one) => [one.heading, one.body]);
}

const BLOCKED = ["Blocked in the terminal", "One"];
const TURN_OVER = ["Turn ended", "One"];
const WORKING_AGAIN = ["Paused, but working again", "One"];

function decision(detail: string) {
  return ["Decision to make", "One: " + detail];
}

function permission(description: string) {
  return ["Permission to give", "One: Bash wants to run: " + description];
}

test("an item that newly needs the user notifies once", () => {
  const tab = hiddenTab(NEEDS_YOU);
  assert.deepStrictEqual(tab.see(session()), []);
  assert.deepStrictEqual(tab.see(session({ items: [item("a")] })), [
    {
      heading: "Decision to make",
      body: "One: Item a",
      tag: "agent-board s1 a",
      sid: "s1",
      view: null,
      item: "a",
    },
  ]);
  assert.deepStrictEqual(tab.see(session({ items: [item("a")] })), []);
});

test("nothing that was so at the first poll notifies", () => {
  const tab = hiddenTab(BOTH);
  const all = [
    blocked(T1, [prompt("dialog:1-1", "List files")], { items: [item("a")] }),
    turn("finished", T1, { id: "s2" }),
  ];
  assert.deepStrictEqual(tab.see(...all), []);
  assert.deepStrictEqual(tab.see(...all), []);
  assert.deepStrictEqual(tab.shared.record, {});
});

test("several items of a session give one notification with their number", () => {
  const tab = hiddenTab(NEEDS_YOU);
  tab.see(session());
  const [one, ...rest] = tab.see(session({ items: [item("b"), item("a")] }));
  assert.deepStrictEqual(rest, []);
  assert.deepStrictEqual(words([one]), [["2 decisions to make", "One"]]);
  assert.strictEqual(one.tag, "agent-board s1 a,b");
});

test("only the new item of a session counts", () => {
  const tab = hiddenTab(NEEDS_YOU);
  tab.see(session({ items: [item("a")] }));
  assert.deepStrictEqual(
    words(tab.see(session({ items: [item("a"), item("b")] }))),
    [decision("Item b")],
  );
  assert.deepStrictEqual(Object.keys(tab.shared.record), ["s1/b"]);
});

test("each session has its own notification, in the board's order", () => {
  const tab = hiddenTab(NEEDS_YOU);
  tab.see();
  const raised = tab.see(
    session({ id: "s2", title: "Two", items: [item("a")] }),
    session({ items: [item("a")] }),
  );
  assert.deepStrictEqual(
    raised.map((one) => [one.sid, one.body]),
    [
      ["s2", "Two: Item a"],
      ["s1", "One: Item a"],
    ],
  );
});

test("an item without a title says so", () => {
  const tab = hiddenTab(NEEDS_YOU);
  tab.see(session());
  assert.deepStrictEqual(words(tab.see(session({ items: [item("a", "")] }))), [
    decision("Untitled item"),
  ]);
});

test("an item that stops needing the user and needs them again notifies again", () => {
  const tab = hiddenTab(NEEDS_YOU);
  tab.see(session());
  assert.strictEqual(tab.see(session({ items: [item("a")] })).length, 1);
  assert.deepStrictEqual(tab.see(session()), []);
  assert.deepStrictEqual(tab.shared.record, {});
  assert.strictEqual(tab.see(session({ items: [item("a")] })).length, 1);
});

test("a visible page raises nothing and records what it shows", () => {
  const tab = new Tab(browser(BOTH), false);
  tab.see(session(), working({ id: "s2" }));
  const board = [
    blocked(T1, [prompt("dialog:1-1", "List files")], { items: [item("a")] }),
    turn("finished", T1, { id: "s2" }),
  ];
  assert.deepStrictEqual(tab.see(...board), []);
  assert.deepStrictEqual(Object.keys(tab.shared.record).sort(), [
    "s1/a",
    "s1/blocked/" + T1,
    "s1/dialog:1-1",
    "s2/turn/" + T1,
  ]);
  tab.hidden = true;
  assert.deepStrictEqual(tab.see(...board), []);
});

test("a visible page keeps the time at which a key was recorded", () => {
  const tab = new Tab(browser(NEEDS_YOU), false);
  tab.poll(session({ items: [item("a")] }));
  const first = tab.shared.record["s1/a"];
  assert.strictEqual(first, START + FETCH_MS);
  tab.poll(session({ items: [item("a")] }));
  assert.strictEqual(tab.shared.record["s1/a"], first);
});

test("a page that becomes visible within the settle time raises and records nothing", () => {
  const tab = hiddenTab(NEEDS_YOU);
  tab.poll(session());
  tab.poll(session({ items: [item("a")] }));
  tab.hidden = false;
  assert.deepStrictEqual(tab.settle(), []);
  assert.deepStrictEqual(tab.shared.record, {});
});

for (const [name, before, after] of [
  ["an item", session(), session({ items: [item("a")] })],
  ["a block", working(), blocked(T2, [prompt("dialog:1-1", "List files")])],
  ["an ended turn", working(), turn("finished", T2)],
] satisfies [string, NoticeSession, NoticeSession][]) {
  test(`${name} notifies once across two hidden tabs`, () => {
    const shared = browser(BOTH);
    const tabs = [new Tab(shared, true), new Tab(shared, true)];
    tabs.forEach((tab) => tab.poll(before));
    tabs.forEach((tab) => tab.poll(after));
    assert.deepStrictEqual(
      tabs.map((tab) => tab.settle().length),
      [1, 0],
    );
    tabs.forEach((tab) => assert.deepStrictEqual(tab.see(after), []));
  });

  test(`${name} that a visible tab shows by then does not notify from a hidden one`, () => {
    const shared = browser(BOTH);
    const hidden = new Tab(shared, true);
    const visible = new Tab(shared, false);
    hidden.poll(before);
    visible.poll(before);
    hidden.poll(after);
    assert.strictEqual(hidden.waiting.length, 1);
    visible.poll(after);
    assert.deepStrictEqual(hidden.settle(), []);
  });

  test(`${name} that is over before the settle time ends does not notify`, () => {
    const tab = hiddenTab(BOTH);
    tab.poll(before);
    tab.poll(after);
    const waiting = tab.waiting;
    assert.strictEqual(waiting.length, 1);
    tab.poll(before);
    tab.waiting = waiting;
    assert.deepStrictEqual(tab.settle(), []);
    assert.deepStrictEqual(tab.shared.record, {});
  });
}

test("of several new items only those that still need the user count", () => {
  const tab = hiddenTab(NEEDS_YOU);
  tab.poll(session());
  tab.poll(session({ items: [item("a"), item("b")] }));
  const waiting = tab.waiting;
  tab.poll(session({ items: [item("b")] }));
  tab.waiting = waiting;
  assert.deepStrictEqual(words(tab.settle()), [decision("Item b")]);
});

test("a board drops only the entries recorded before it was fetched", () => {
  const step = NotificationRules.poll({
    previous: null,
    current: [],
    record: malformedRecord({
      "s1/old": START - 1,
      "s1/new": START,
      "s1/odd": "x",
    }),
    kinds: NotificationRules.kindsOn(NEEDS_YOU),
    hidden: true,
    startedAt: START,
    now: START + FETCH_MS,
  });
  assert.deepStrictEqual(Object.keys(step.record!), ["s1/new"]);
});

test("the record handed in is not changed", () => {
  const record = Object.freeze({ "s1/old": START - 1 });
  const tab = new Tab(browser(NEEDS_YOU, record), false);
  tab.poll(session({ items: [item("a")] }));
  assert.deepStrictEqual(record, { "s1/old": START - 1 });
  assert.deepStrictEqual(Object.keys(tab.shared.record), ["s1/a"]);
});

test("a session that becomes blocked with a mirrored item gives one notice, of the block", () => {
  const tab = hiddenTab(BOTH);
  tab.see(working());
  assert.deepStrictEqual(
    tab.see(blocked(T2, [prompt("dialog:1-1", "List files")])),
    [
      {
        heading: "Permission to give",
        body: "One: Bash wants to run: List files",
        tag: "agent-board s1 blocked dialog:1-1",
        sid: "s1",
        view: "control",
        item: null,
      },
    ],
  );
  assert.deepStrictEqual(Object.keys(tab.shared.record).sort(), [
    "s1/blocked/" + T2,
    "s1/dialog:1-1",
  ]);
});

test("a question is told with its first question", () => {
  const tab = hiddenTab(BOTH);
  tab.see(working());
  const question = {
    id: "dialog:1-1",
    kind: "question",
    questions: [{ question: "Which\ncolour?" }, { question: "Which size?" }],
  };
  assert.deepStrictEqual(words(tab.see(blocked(T2, [question]))), [
    ["Question to answer", "One: Which colour?"],
  ]);
});

test("a second prompt of the same block gives another notice", () => {
  const tab = hiddenTab(BOTH);
  tab.see(working());
  const [first] = tab.see(blocked(T2, [prompt("dialog:1-1", "List files")]));
  const [second, ...rest] = tab.see(
    blocked(T2, [prompt("dialog:2-2", "Show the date")]),
  );
  assert.deepStrictEqual(rest, []);
  assert.deepStrictEqual(words([second]), [permission("Show the date")]);
  assert.notStrictEqual(second.tag, first.tag);
});

test("of several new mirrored items the newest is named", () => {
  const tab = hiddenTab(BOTH);
  tab.see(working());
  const both = [prompt("dialog:1-1", "First"), prompt("dialog:2-2", "Second")];
  assert.deepStrictEqual(words(tab.see(blocked(T2, both))), [
    permission("Second"),
  ]);
  assert.deepStrictEqual(tab.see(blocked(T2, both.slice(0, 1))), []);
});

test("a block without a mirrored item gives one notice", () => {
  const tab = hiddenTab(BOTH);
  tab.see(working());
  assert.deepStrictEqual(tab.see(blocked(T2, [])), [
    {
      heading: "Blocked in the terminal",
      body: "One",
      tag: "agent-board s1 blocked " + T2,
      sid: "s1",
      view: "control",
      item: null,
    },
  ]);
  assert.deepStrictEqual(tab.see(blocked(T2, [])), []);
});

test("a mirrored item that comes within the settle time takes the block's place", () => {
  const tab = hiddenTab(BOTH);
  tab.poll(working());
  tab.poll(blocked(T2, []));
  const early = tab.waiting;
  tab.poll(blocked(T2, [prompt("dialog:1-1", "List files")]));
  const late = tab.waiting;
  tab.waiting = early;
  assert.deepStrictEqual(tab.settle(), []);
  tab.waiting = late;
  assert.deepStrictEqual(words(tab.settle()), [permission("List files")]);
});

test("a server restart that loses the mirrored items raises nothing again", () => {
  const shared = browser(BOTH);
  const tab = new Tab(shared, true);
  tab.see(working());
  assert.strictEqual(
    tab.see(blocked(T2, [prompt("dialog:1-1", "List files")])).length,
    1,
  );
  assert.deepStrictEqual(tab.see(blocked(T2, [])), []);
  assert.deepStrictEqual(Object.keys(shared.record), ["s1/blocked/" + T2]);

  const behind = new Tab(shared, true);
  behind.poll(working());
  shared.record["s1/blocked/" + T2] = shared.now;
  assert.deepStrictEqual(behind.see(blocked(T2, [])), []);
});

test("a new item and a block at once give one notice of each kind", () => {
  const tab = hiddenTab(BOTH);
  tab.see(working());
  const raised = tab.see(
    blocked(T2, [prompt("dialog:1-1", "List files")], { items: [item("a")] }),
  );
  assert.deepStrictEqual(
    raised.map((one) => [one.heading, one.body, one.view]),
    [
      [...decision("Item a"), null],
      [...permission("List files"), "control"],
    ],
  );
  assert.notStrictEqual(raised[0].tag, raised[1].tag);
});

for (const [reason, expected] of [
  ["finished", [TURN_OVER]],
  ["error", []],
  ["interrupted", []],
  ["started", []],
  ["toString", []],
] satisfies [string, string[][]][]) {
  test(`a turn that is over by "${reason}" gives ${expected.length} notices of an ended turn`, () => {
    const tab = hiddenTab(TURN_ENDED);
    tab.see(working());
    assert.deepStrictEqual(words(tab.see(turn(reason, T2))), expected);
  });
}

function stopped(errorKind?: string, overrides?: Partial<NoticeSession>) {
  return session({
    derivedState: {
      state: "your_turn",
      reason: "error",
      since: T2,
      errorKind,
    },
    ...overrides,
  });
}

test("a stop on an error is told under what needs the user", () => {
  const tab = hiddenTab(NEEDS_YOU);
  tab.see(working());
  assert.deepStrictEqual(tab.see(stopped("rate_limit")), [
    {
      heading: "Stopped on an error",
      body: "One: the rate limit was reached",
      tag: "agent-board s1 error " + T2,
      sid: "s1",
      view: null,
      item: null,
    },
  ]);
  assert.deepStrictEqual(Object.keys(tab.shared.record), ["s1/error/" + T2]);
});

test("a stop on an error of no known kind is told without one", () => {
  for (const errorKind of [undefined, "unknown", "constructor"]) {
    const tab = hiddenTab(NEEDS_YOU);
    tab.see(working());
    assert.deepStrictEqual(words(tab.see(stopped(errorKind))), [
      ["Stopped on an error", "One"],
    ]);
  }
});

test("neither a silenced nor a paused session tells of a stop on an error", () => {
  for (const overrides of [{ silenced: true }, { paused: true }] as const) {
    const tab = hiddenTab(BOTH);
    tab.see(working());
    assert.deepStrictEqual(tab.see(stopped("rate_limit", overrides)), []);
  }
});

test("an ended turn opens the session in the view remembered for it", () => {
  const tab = hiddenTab(TURN_ENDED);
  tab.see(working());
  assert.deepStrictEqual(tab.see(turn("finished", T2)), [
    {
      heading: "Turn ended",
      body: "One",
      tag: "agent-board s1 turn " + T2,
      sid: "s1",
      view: null,
      item: null,
    },
  ]);
});

test("a report never needs the user", () => {
  const report = { id: "r", kind: "report", status: "open", title: "Read me" };
  assert.deepStrictEqual(NotificationRules.needsYou([report]), []);
});

test("several reports of a session give one notification with their number", () => {
  const tab = hiddenTab(REPORTS);
  tab.see(session());
  const [one, ...rest] = tab.see(
    session({ reports: [report("b"), report("a")] }),
  );
  assert.deepStrictEqual(rest, []);
  assert.deepStrictEqual(words([one]), [["2 reports to read", "One"]]);
  assert.strictEqual(one.tag, "agent-board s1 reports a,b");
});

test("only the reports notified of are recorded", () => {
  const tab = hiddenTab(REPORTS);
  tab.see(session({ reports: [report("a")] }));
  assert.deepStrictEqual(
    words(tab.see(session({ reports: [report("a"), report("b")] }))),
    [["Report to read", "One: Item b"]],
  );
  assert.deepStrictEqual(Object.keys(tab.shared.record), ["s1/b"]);
});

test("each switch turns on its own kinds only", () => {
  const before = [working(), working({ id: "s2" })];
  const after = [
    blocked(T2, [], { items: [item("a")], reports: [report("r")] }),
    turn("finished", T2, { id: "s2" }),
  ];
  for (const [switches, expected] of [
    [{}, []],
    [NEEDS_YOU, [decision("Item a"), BLOCKED]],
    [TURN_ENDED, [TURN_OVER]],
    [BOTH, [decision("Item a"), BLOCKED, TURN_OVER]],
    [REPORTS, [["Report to read", "One: Item r"]]],
  ] satisfies [Partial<Switches>, string[][]][]) {
    const tab = hiddenTab(switches);
    tab.see(...before);
    assert.deepStrictEqual(words(tab.see(...after)), expected);
  }
});

test("with every kind off the record is not written", () => {
  const input = {
    previous: [],
    current: [],
    waiting: [],
    record: { "s1/old": 1 },
    kinds: NotificationRules.kindsOn({}),
    hidden: true,
    startedAt: START,
    now: START,
  };
  assert.strictEqual(NotificationRules.poll(input).record, null);
  assert.strictEqual(NotificationRules.settle(input).record, null);
});

test("switching a kind on notifies of nothing old", () => {
  const tab = hiddenTab({});
  tab.see(working());
  tab.see(turn("finished", T1, { items: [item("a")] }));
  tab.shared.switches = BOTH;
  assert.deepStrictEqual(
    tab.see(turn("finished", T1, { items: [item("a")] })),
    [],
  );
  assert.deepStrictEqual(
    words(tab.see(turn("finished", T2, { items: [item("a")] }))),
    [TURN_OVER],
  );
});

test("a kind switched off within the settle time is not raised", () => {
  const tab = hiddenTab(BOTH);
  tab.poll(working());
  tab.poll(turn("finished", T2, { items: [item("a")] }));
  tab.shared.switches = NEEDS_YOU;
  assert.deepStrictEqual(words(tab.settle()), [decision("Item a")]);
});

test("two turns that end between polls give one notice, a later one another", () => {
  const tab = hiddenTab(TURN_ENDED);
  tab.see(working());
  assert.strictEqual(tab.see(turn("finished", T1)).length, 1);
  assert.strictEqual(tab.see(turn("finished", T2)).length, 1);
  assert.deepStrictEqual(Object.keys(tab.shared.record), ["s1/turn/" + T2]);
});

test("a session without a derived state notifies of its items only", () => {
  const tab = hiddenTab(BOTH);
  tab.see(session());
  assert.deepStrictEqual(words(tab.see(session({ items: [item("a")] }))), [
    decision("Item a"),
  ]);
  for (const derivedState of [
    null,
    {},
    { state: "blocked" },
    { state: "your_turn", reason: "finished" },
  ])
    assert.deepStrictEqual(
      NotificationRules.notices([session({ derivedState })]),
      [],
    );
});

test("an ended session has no notices", () => {
  assert.deepStrictEqual(
    NotificationRules.notices([
      blocked(T1, [prompt("dialog:1-1", "List files")], {
        ended: true,
        items: [item("a")],
      }),
      turn("finished", T1, { id: "s2", ended: true }),
    ]),
    [],
  );
});

test("entries of a kind that is off stay while they hold and are never added", () => {
  const recorded = { ["s1/turn/" + T1]: 1, ["s2/turn/" + T1]: 1 };
  const tab = new Tab(browser(NEEDS_YOU, recorded), false);
  tab.poll(
    turn("finished", T1, { items: [item("a")] }),
    turn("finished", T2, { id: "s2" }),
  );
  assert.deepStrictEqual(Object.keys(tab.shared.record).sort(), [
    "s1/a",
    "s1/turn/" + T1,
  ]);
});

test("a paused session that works again is told of once, under the switch of what needs the user", () => {
  const again = (askedAt: string) =>
    working({ paused: true, workingAgain: askedAt });
  for (const [switches, expected] of [
    [NEEDS_YOU, [WORKING_AGAIN]],
    [{ turnEnded: true, reports: true }, []],
  ] satisfies [Partial<Switches>, string[][]][]) {
    const tab = hiddenTab(switches);
    tab.see(working({ paused: true }));
    assert.deepStrictEqual(words(tab.see(again(T1))), expected);
    assert.deepStrictEqual(tab.see(again(T1)), []);
    assert.deepStrictEqual(words(tab.see(again(T2))), expected);
  }
});

test("the turn of a paused session is not told of, what it needs is", () => {
  const paused = { paused: true } as const;
  assert.deepStrictEqual(
    NotificationRules.notices([
      turn("finished", T1, { ...paused, items: [item("a")] }),
      blocked(T1, [], { ...paused, id: "s2" }),
    ]).map(({ sid, kind }) => [sid, kind]),
    [
      ["s1", "items"],
      ["s2", "blocked"],
    ],
  );
});

test("a silenced session has no notices of any kind", () => {
  const silenced = { silenced: true } as const;
  assert.deepStrictEqual(
    NotificationRules.notices([
      blocked(T1, [], {
        ...silenced,
        items: [item("a")],
        reports: [item("r")],
      }),
      turn("finished", T1, { ...silenced, id: "s2" }),
      working({ ...silenced, id: "s3", paused: true, workingAgain: T1 }),
    ]),
    [],
  );
});

test("a notification says what it is for in its heading and whose it is in its body", () => {
  const item = (id: string, kind: string, title?: string) => ({
    id,
    kind,
    title,
    status: "open",
  });
  const items = (...all: unknown[]) => ({ items: all });
  const yourTurn = (reason: string, errorKind?: string) => ({
    derivedState: { state: "your_turn", reason, errorKind, since: T1 },
  });
  const blockedOn = (...mirroredItems: unknown[]) => ({
    derivedState: { state: "blocked", since: T1 },
    mirroredItems,
  });
  const question = (first: string) =>
    blockedOn({
      id: "asked",
      kind: "question",
      questions: [{ question: first }, { question: "And which after it?" }],
    });
  const run = (description: string) => blockedOn(prompt("run", description));
  const workingAgain = {
    pause: {
      state: "paused",
      forced: false,
      words: "Paused, working again",
      askedAt: T1,
      pausedAt: T1,
      workingAgain: { since: T2, noticeDue: true },
    },
  };

  const fence = item("fence", "decision", "Paint the fence or stain it");
  const path = item("path", "decision", "Gravel or bark for the path");
  const hedge = item("hedge", "decision", "Keep the hedge");
  const compost = item("compost", "action", "Buy compost");
  const shears = item("shears", "action", "Sharpen the shears");
  const butt = item("butt", "action", "Empty the water butt");
  const soil = item("soil", "report", "What the soil test found");
  const frost = item("frost", "report", "When the last frost was");
  const seeds = item("seeds", "report", "Which seeds came up");

  const rows: [object, string, string][] = [
    [
      items(fence),
      "Decision to make",
      "Tidy the garden: Paint the fence or stain it",
    ],
    [items(compost), "Action to take", "Tidy the garden: Buy compost"],
    [items(fence, path, hedge), "3 decisions to make", "Tidy the garden"],
    [items(compost, shears, butt), "3 actions to take", "Tidy the garden"],
    [items(fence, path, compost), "3 items need you", "Tidy the garden"],
    [
      items(item("bare", "decision")),
      "Decision to make",
      "Tidy the garden: Untitled item",
    ],
    [
      items(soil),
      "Report to read",
      "Tidy the garden: What the soil test found",
    ],
    [items(soil, frost, seeds), "3 reports to read", "Tidy the garden"],
    [
      question("Which bed first?"),
      "Question to answer",
      "Tidy the garden: Which bed first?",
    ],
    [question(" \n "), "Question to answer", "Tidy the garden"],
    [
      blockedOn({ id: "plan", kind: "plan" }),
      "Plan to approve",
      "Tidy the garden",
    ],
    [
      run("Water the beds"),
      "Permission to give",
      "Tidy the garden: Bash wants to run: Water the beds",
    ],
    [run(""), "Permission to give", "Tidy the garden: Bash wants to run"],
    [blockedOn(), "Blocked in the terminal", "Tidy the garden"],
    [
      yourTurn("error", "rate_limit"),
      "Stopped on an error",
      "Tidy the garden: the rate limit was reached",
    ],
    [yourTurn("error", "unknown"), "Stopped on an error", "Tidy the garden"],
    [yourTurn("finished"), "Turn ended", "Tidy the garden"],
    [workingAgain, "Paused, but working again", "Tidy the garden"],
  ];

  for (const [members, heading, body] of rows) {
    const one = {
      id: "s1",
      live: true,
      displayedTitle: "Tidy the garden",
      ...members,
    } as unknown as Session;
    const made = NotificationRules.notices([
      NotificationRules.input(one, one.items),
    ]);
    assert.deepStrictEqual(
      words(made.map(NotificationRules.shown)),
      [[heading, body]],
      JSON.stringify(members),
    );
  }
});

const HELD: DeployCall = {
  key: "held:shop-42:1",
  kind: "held",
  id: "shop-42",
  repo: "shop",
  number: 42,
};

test("a deploy that waits notifies once, and again when it waits anew", () => {
  const tab = hiddenTab(NEEDS_YOU);
  assert.deepStrictEqual(tab.seeCalls(), []);
  assert.deepStrictEqual(tab.seeCalls(HELD), [
    {
      heading: "Deploy waits for your signal",
      body: "shop #42",
      tag: "agent-board deploys held:shop-42:1",
      sid: "deploys",
      view: null,
      item: "shop-42",
    },
  ]);
  assert.deepStrictEqual(tab.seeCalls(HELD), []);
  assert.deepStrictEqual(
    words(tab.seeCalls({ ...HELD, key: "held:shop-42:2" })),
    [["Deploy waits for your signal", "shop #42"]],
  );
});

test("a deploy that no longer waits is forgotten", () => {
  const tab = hiddenTab(NEEDS_YOU);
  tab.seeCalls();
  tab.seeCalls(HELD);
  assert.deepStrictEqual(Object.keys(tab.shared.record), [HELD.key]);
  tab.seeCalls();
  assert.deepStrictEqual(Object.keys(tab.shared.record), []);
  assert.strictEqual(tab.seeCalls(HELD).length, 1);
});

test("a deploy that waited at the first poll does not notify", () => {
  const tab = hiddenTab(NEEDS_YOU);
  assert.deepStrictEqual(tab.seeCalls(HELD), []);
  assert.deepStrictEqual(tab.seeCalls(HELD), []);
});

test("a deploy that waits is under the switch of what needs the user", () => {
  const tab = hiddenTab({ turnEnded: true, reports: true });
  tab.seeCalls();
  assert.deepStrictEqual(tab.seeCalls(HELD), []);
});

test("a board's payload gives the notices of every case", () => {
  const files = fs.readdirSync(CASES);
  assert.ok(files.length > 0);
  for (const file of files) {
    const {
      name,
      sessions,
      deploys,
      notices,
    }: {
      name: string;
      sessions: Session[];
      deploys?: DeploysSummary;
      notices: unknown;
    } = JSON.parse(fs.readFileSync(path.join(CASES, file), "utf8"));
    const made = [
      ...NotificationRules.notices(
        sessions.map((one) => NotificationRules.input(one, one.items)),
      ),
      ...NotificationRules.noticesOfDeploys(deploys?.calls ?? []),
    ].map((one) => ({
      ...one,
      entries: one.entries.map(({ key, id, of, detail }) => ({
        key,
        id,
        of,
        ...(detail !== undefined && { detail }),
      })),
      ...NotificationRules.shown(one),
    }));
    assert.deepStrictEqual(made, notices, `${file}: ${name}`);
  }
});
