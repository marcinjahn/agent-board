import assert from "node:assert";
import { describe, test } from "vitest";

import type {
  DeployEntry,
  DeployHub,
  DeployLine,
  DeploysSummary,
} from "../../src/payloads.ts";
import {
  deployChip,
  deployedShown,
  deployRef,
  deploysRow,
  deployTargetOf,
  deployTitle,
  hubLine,
  isDeployHub,
  itemDeploy,
  lastRun,
  lineWords,
  noteCount,
  noteFits,
  noteSent,
  pressesOf,
  resendable,
  rowPressesOf,
  runChip,
  runLabel,
  sectionsOf,
  waitWords,
  withRequests,
} from "../../src/rules/deploys.ts";
import { clockText } from "../../src/rules/time-ago.ts";

const NOW = Date.parse("2026-03-04T12:00:00Z");

function entry(changes: Partial<DeployEntry> = {}): DeployEntry {
  return {
    id: "7",
    url: "https://github.com/harbour/ferry-times/pull/12",
    owner: "harbour",
    repo: "ferry-times",
    number: 12,
    title: "Show the winter timetable",
    order: 1,
    state: "queued",
    requestedBy: "owner",
    requestedAt: "2026-03-04T10:00:00Z",
    signals: [],
    runs: [],
    lines: [],
    section: "under_way",
    can: [],
    ...changes,
  };
}

function hub(changes: Partial<DeployHub>): DeployHub {
  return { state: "none", needing: 0, canStart: false, ...changes };
}

function summary(changes: Partial<DeploysSummary>): DeploysSummary {
  return {
    stamp: "1",
    waiting: 0,
    underWay: 0,
    offered: 0,
    calls: [],
    ...changes,
  };
}

describe("the row of the deploys", () => {
  test("is not there while the board says nothing of them", () => {
    assert.strictEqual(deploysRow(null, false), null);
  });

  test.each<[Partial<DeploysSummary>, string[]]>([
    [{}, []],
    [{ waiting: 1 }, ["1 waits for you"]],
    [{ waiting: 2, underWay: 1 }, ["2 wait for you", "1 under way"]],
    [{ underWay: 3, offered: 4 }, ["3 under way", "4 offered"]],
  ])(
    "counts what there is, each in a part of the line: %j",
    (counts, texts) => {
      assert.deepStrictEqual(
        deploysRow(summary(counts), false)?.parts,
        texts.map((text) => ({ text })),
      );
    },
  );

  test("calls for the user with what waits alone, not with what is offered", () => {
    assert.strictEqual(deploysRow(summary({ offered: 4 }), true)?.waiting, 0);
    assert.strictEqual(deploysRow(summary({ waiting: 2 }), true)?.waiting, 2);
  });
});

test("a session is the hub if it declares the view of the hub", () => {
  assert.strictEqual(isDeployHub({ declaredViews: ["deployments"] }), true);
  assert.strictEqual(isDeployHub({ declaredViews: ["initiative"] }), false);
  assert.strictEqual(isDeployHub({}), false);
});

describe("the line of the hub", () => {
  test.each<[string, DeployHub, string]>([
    ["none", hub({}), "No hub runs."],
    [
      "none, one needs it",
      hub({ needing: 1 }),
      "No hub runs. 1 deployment needs one.",
    ],
    [
      "none, more need it",
      hub({ needing: 3 }),
      "No hub runs. 3 deployments need one.",
    ],
    ["starting", hub({ state: "starting" }), "Hub starting…"],
    ["paused", hub({ state: "paused" }), "Hub: paused"],
    [
      "declared",
      hub({ state: "declared", sid: "h", title: "Harbour deploys" }),
      "No hub is accepted yet.",
    ],
    [
      "keyless",
      hub({ state: "keyless" }),
      "This hub has no key of its own; start a fresh one",
    ],
    ["failed", hub({ state: "failed" }), "The hub did not start."],
    ["not known", hub({ state: "resting" }), "Hub: resting"],
  ])("%s", (_name, state, words) => {
    assert.strictEqual(hubLine(state, NOW).words, words);
  });

  test("says since when it runs and where", () => {
    const since = "2026-03-04T09:15:00Z";
    const words = "Hub: running since " + clockText(since, NOW);
    const running = hub({ state: "running", since });
    assert.strictEqual(
      hubLine({ ...running, location: "cage" }, NOW).words,
      words + ", in a cage",
    );
    assert.strictEqual(
      hubLine({ ...running, location: "host" }, NOW).words,
      words + ", on the host",
    );
  });

  test("says why there is none, as trouble", () => {
    const none = hubLine(hub({ problem: "claude is missing." }), NOW);
    assert.strictEqual(none.words, "No hub can be started: claude is missing.");
    assert.strictEqual(none.trouble, true);
    const failed = hub({ state: "failed", problem: "It ended at once." });
    assert.strictEqual(hubLine(failed, NOW).words, "It ended at once.");
    assert.strictEqual(hubLine(failed, NOW).trouble, true);
    assert.strictEqual(hubLine(hub({}), NOW).trouble, false);
  });

  test("offers a start only where the server allows one", () => {
    for (const state of ["none", "paused", "failed", "keyless"]) {
      const allowed = hub({ state, canStart: true });
      assert.strictEqual(hubLine(allowed, NOW).start, true, state);
      assert.strictEqual(hubLine(hub({ state }), NOW).start, false, state);
    }
  });
});

describe("the sections", () => {
  test("are the server's, in its order, and one that is not known is under way", () => {
    const sections = sectionsOf({
      entries: [
        entry({ id: "1", section: "under_way" }),
        entry({ id: "2", section: "waiting", state: "queued" }),
        entry({ id: "3", section: "resting" }),
        entry({ id: "4", section: "under_way", state: "failed" }),
      ],
    });
    assert.deepStrictEqual(
      sections.waiting.map(({ id }) => id),
      ["2"],
    );
    assert.deepStrictEqual(
      sections.underWay.map(({ id }) => id),
      ["1", "3", "4"],
    );
  });

  test("list the deployed ones from the last finished", () => {
    const deployed = (id: string, finishedAt?: string) =>
      entry({
        id,
        section: "deployed",
        ...(finishedAt !== undefined && { finishedAt }),
      });
    const sections = sectionsOf({
      entries: [
        deployed("early", "2026-03-04T08:00:00Z"),
        deployed("no end"),
        deployed("late", "2026-03-04T11:00:00Z"),
      ],
    });
    assert.deepStrictEqual(
      sections.deployed.map(({ id }) => id),
      ["late", "no end", "early"],
    );
  });

  test("show five of the deployed ones until all are asked for", () => {
    const deployed = Array.from({ length: 7 }, (_, at) =>
      entry({ id: String(at) }),
    );
    const some = deployedShown(deployed, false);
    assert.strictEqual(some.shown.length, 5);
    assert.strictEqual(some.more, 2);
    const all = deployedShown(deployed, true);
    assert.strictEqual(all.shown.length, 7);
    assert.strictEqual(all.more, 0);
  });
});

test("an entry is known by its title, else by its repository and number", () => {
  assert.strictEqual(deployTitle(entry()), "Show the winter timetable");
  assert.strictEqual(deployTitle(entry({ title: null })), "ferry-times#12");
  assert.strictEqual(deployRef(entry({ number: null })), "ferry-times");
});

test("a state that is not known is shown as it is written", () => {
  assert.deepStrictEqual(deployChip("needs_you"), ["warn", "Needs you"]);
  assert.deepStrictEqual(deployChip("resting"), ["", "resting"]);
  assert.deepStrictEqual(deployChip("toString"), ["", "toString"]);
  assert.deepStrictEqual(runChip({ state: "failed" }), ["bad", "Failed"]);
  assert.strictEqual(runChip({}), null);
});

describe("the last run in the row of an entry", () => {
  test("has a chip only where it says more than the one of the entry", () => {
    const runOf = (state: string, runState: string) =>
      lastRun({ state, runs: [{ state: runState, stage: "staging" }] });
    assert.deepStrictEqual(runOf("failed", "failed"), {
      stage: "staging",
      chip: null,
    });
    assert.deepStrictEqual(runOf("deploying", "running"), {
      stage: "staging",
      chip: ["accent", "Running"],
    });
  });

  test("is the last of them, or none", () => {
    const runs = [{ stage: "staging" }, { stage: "production" }];
    assert.deepStrictEqual(lastRun({ state: "deploying", runs }), {
      stage: "production",
      chip: null,
    });
    assert.strictEqual(lastRun({ state: "queued", runs: [] }), null);
  });
});

test("a run without a name is still one", () => {
  assert.strictEqual(runLabel({ label: "Production" }), "Production");
  assert.strictEqual(runLabel({}), "Workflow run");
});

describe("what an entry waits for", () => {
  test("is a held one's step in the hub's own words", () => {
    const held = entry({
      waits: "held",
      hold: { before: "the release", since: "2026-03-04T11:00:00Z" },
    });
    assert.strictEqual(
      waitWords(held),
      "Waiting for your signal before: the release",
    );
  });

  test.each([
    ["asks", "The hub asks about it."],
    ["needs_hub", "It needs a hub."],
    ["failed", ""],
    ["resting", ""],
  ])("%s", (waits, words) => {
    assert.strictEqual(waitWords(entry({ waits })), words);
  });

  test("is not worked out where the server names nothing", () => {
    assert.strictEqual(waitWords(entry({ state: "needs_you" })), "");
  });
});

describe("the presses of an entry", () => {
  const labels = (changes: Partial<DeployEntry>) =>
    pressesOf(entry(changes)).map(({ label }) => label);

  test("are those the server allows, whatever the state", () => {
    assert.deepStrictEqual(labels({ state: "failed", can: [] }), []);
    assert.deepStrictEqual(
      labels({ can: ["call_off", "go_on", "note", "resend"] }),
      ["Go on", "Call off"],
    );
    assert.deepStrictEqual(labels({ can: ["give_up", "deploy_again"] }), [
      "Deploy again",
      "Give up",
    ]);
  });

  test("have one to go without the note that the hub does not read", () => {
    assert.deepStrictEqual(labels({ waits: "note_unread", can: ["note"] }), [
      "Deploy without the note",
    ]);
    assert.deepStrictEqual(labels({ waits: "note_unread", can: [] }), []);
    assert.deepStrictEqual(labels({ can: ["note"] }), []);
  });

  test("ask first only where they end the entry", () => {
    const presses = pressesOf(
      entry({ can: ["go_on", "deploy_again", "call_off", "give_up"] }),
    );
    assert.deepStrictEqual(
      presses.map(({ question }) => question),
      [
        undefined,
        undefined,
        "Call off ferry-times#12?",
        "Give up ferry-times#12?",
      ],
    );
  });

  test("leave calling off to the sheet for a row that is under way", () => {
    const inRow = (changes: Partial<DeployEntry>) =>
      rowPressesOf(entry(changes)).map(({ label }) => label);
    const can = ["call_off"];
    assert.deepStrictEqual(inRow({ section: "under_way", can }), []);
    assert.deepStrictEqual(labels({ section: "under_way", can }), ["Call off"]);
    assert.deepStrictEqual(
      inRow({ section: "waiting", can: ["go_on", "call_off"] }),
      ["Go on", "Call off"],
    );
    assert.deepStrictEqual(
      inRow({ section: "waiting", can: ["deploy_again", "give_up"] }),
      ["Deploy again", "Give up"],
    );
  });

  test("send a line again only where the server allows it", () => {
    const lines: DeployLine[] = [
      { kind: "go_on", state: "unconfirmed", at: "2026-03-04T11:00:00Z" },
    ];
    assert.strictEqual(resendable(entry({ lines })), false);
    assert.strictEqual(resendable(entry({ lines, can: ["resend"] })), true);
  });
});

test.each<[DeployLine["kind"], DeployLine["state"], string, string]>([
  ["requested", "due", "Request", "not sent yet"],
  ["note_changed", "sent", "Changed note", "sent, not confirmed yet"],
  ["go_on", "confirmed", "Go on", "received"],
  ["called_off", "unconfirmed", "Call off", "sent, but not confirmed"],
  ["resting", "lost", "resting", "lost"],
])("a line %s that is %s is worded", (kind, state, what, delivery) => {
  const line = { kind, state, at: "2026-03-04T11:00:00Z" };
  assert.deepStrictEqual(lineWords(line), { what, delivery });
});

describe("a note", () => {
  test("fits up to 500 characters, of which an emoji is one", () => {
    assert.strictEqual(noteFits("a".repeat(500)), true);
    assert.strictEqual(noteFits("a".repeat(501)), false);
    assert.strictEqual(noteFits("\u{1F6A2}".repeat(500)), true);
  });

  test("shows its count near the limit alone", () => {
    assert.strictEqual(noteCount("a".repeat(449)), "");
    assert.strictEqual(noteCount("a".repeat(450)), "450 of 500");
    assert.strictEqual(noteCount("\u{1F6A2}".repeat(501)), "501 of 500");
  });

  test("is sent as typed, and a blank one is none", () => {
    assert.strictEqual(noteSent(" after noon\n"), " after noon\n");
    assert.strictEqual(noteSent(" \n"), null);
  });
});

describe("a request that the queue does not show yet", () => {
  const at = "2026-03-04T11:59:00Z";
  const request = (number: number, note: string | null = null) => ({
    url: "https://github.com/harbour/ferry-times/pull/" + number,
    repo: "ferry-times",
    number,
    title: "Show the winter timetable",
    note,
    at,
  });
  const offer = (number: number) => ({
    sid: "a",
    item: "pr-" + number,
    url: request(number).url,
    owner: "harbour",
    repo: "ferry-times",
    number,
    title: "Show the winter timetable",
  });

  test("stands for itself, and its offer is gone", () => {
    const asked = request(13, "after noon");
    const { entries, offers, requested } = withRequests(
      { entries: [entry()], offers: [offer(13), offer(14)] },
      { [asked.url]: asked },
    );
    assert.deepStrictEqual(entries, [entry()]);
    assert.deepStrictEqual(offers, [offer(14)]);
    assert.deepStrictEqual(requested, [asked]);
  });

  test("renews the entry of its pull request, with nothing of the deploy before", () => {
    const failed = entry({
      state: "failed",
      section: "waiting",
      note: { text: "before noon", at: "2026-03-04T10:00:00Z" },
      hubNote: "The tests failed",
      runs: [{ url: "https://github.com/harbour/ferry-times/actions/runs/1" }],
      can: ["deploy_again"],
    } as Partial<DeployEntry>);
    const asked = request(12, "after noon");
    const { entries, requested } = withRequests(
      { entries: [failed], offers: [] },
      { [asked.url]: asked },
    );
    assert.deepStrictEqual(requested, []);
    assert.deepStrictEqual(entries, [
      entry({
        state: "requested",
        requestedAt: at,
        note: { text: "after noon", at },
      }),
    ]);
  });
});

describe("the pull request of an item", () => {
  test("can be deployed where the server says so, and may be offered", () => {
    const deploy = { can: true };
    assert.deepStrictEqual(itemDeploy({ kind: "pr", deploy }), {
      can: true,
      offered: false,
    });
    assert.deepStrictEqual(
      itemDeploy({ kind: "pr", deploy, deployReady: true }),
      { can: true, offered: true },
    );
  });

  test("tells the state of its entry", () => {
    assert.deepStrictEqual(
      itemDeploy({ kind: "pr", deploy: { id: "7", state: "queued" } }),
      { can: false, id: "7", state: "queued" },
    );
  });

  test("has nothing to do with the deploys where the server says nothing", () => {
    assert.strictEqual(itemDeploy({ kind: "pr", deployReady: true }), null);
    assert.strictEqual(itemDeploy({ kind: "pr", deploy: {} }), null);
    assert.strictEqual(
      itemDeploy({ kind: "action", deploy: { can: true } }),
      null,
    );
  });

  test("is named as the queue names it", () => {
    const url = "https://github.com/harbour/ferry-times/pull/12";
    const target = { url, repo: "ferry-times", number: 12, title: "Winter" };
    const { title } = target;
    for (const item of [
      { url, title },
      { url, title, repo: "ferry-times", number: 12 },
      { url, title, repo: "harbour/ferry-times", number: "12" },
    ])
      assert.deepStrictEqual(deployTargetOf(item), target);
  });
});
