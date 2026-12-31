import assert from "node:assert";
import { describe, test } from "vitest";

import type {
  DeployEntry,
  DeployFollowed,
  DeployHub,
  DeployJob,
  DeployLine,
  DeploysSummary,
  DeployStanding,
} from "../../src/payloads.ts";
import {
  cutTo,
  deployChip,
  deployedShown,
  deployRef,
  deploysRow,
  deployTargetOf,
  deployTitle,
  disagreement,
  githubLines,
  githubUrl,
  hubLine,
  isDeployHub,
  itemDeploy,
  jobWords,
  leftOutWords,
  lastRun,
  leftWords,
  lineWords,
  noteCount,
  noteFits,
  noteSent,
  notReadOfAll,
  notReadOfRow,
  notReadWords,
  pressesOf,
  resendable,
  rowPressesOf,
  runChip,
  runLabel,
  runWords,
  sectionsOf,
  stepsLine,
  followedStanding,
  waitsForWords,
  waitWords,
  withRequests,
} from "../../src/rules/deploys.ts";
import type { Step } from "../../src/rules/deploys.ts";
import { countedAt } from "../../src/rules/host-away.ts";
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

  test.each([
    ["ready_to_merge", "Needs a hub: ready to merge"],
    ["gate", "Needs a hub: a gate waits"],
    ["failed", "Needs a hub: a run failed"],
    ["resting", "It needs a hub."],
  ])("says what a hub is needed for: %s", (needs, words) => {
    assert.strictEqual(waitWords(entry({ waits: "needs_hub", needs })), words);
  });

  test("is not worked out where the server names nothing", () => {
    assert.strictEqual(waitWords(entry({ state: "needs_you" })), "");
  });
});

test.each([
  ["merged", "waits until it is merged"],
  ["deployed", "waits until it is deployed"],
  ["resting", "waits until it is resting"],
])("a session that waits for %s is told as that", (point, words) => {
  const waiter = { sid: "a", for: point, since: "2026-03-04T11:00:00Z" };
  assert.strictEqual(waitsForWords(waiter), words);
});

test("a followed pull request says where it stands, with no word of a hub", () => {
  const followed: DeployFollowed = {
    url: "https://github.com/harbour/ferry-times/pull/14",
    owner: "harbour",
    repo: "ferry-times",
    number: 14,
    waiting: [],
  };
  assert.strictEqual(followedStanding(followed, NOW), null);
  assert.strictEqual(deployTitle(followed), "ferry-times#14");
  assert.strictEqual(
    followedStanding(
      { ...followed, standing: { kind: "deploying", job: "Build" } },
      NOW,
    ),
    "GitHub: Build is running",
  );
});

describe("a deployment whose host is away", () => {
  const ship: DeployJob = {
    name: "Ship",
    state: "running",
    startedAt: "2026-03-04T11:59:20Z",
  };
  const shipping = entry({
    eta: "2026-03-04T12:04:00Z",
    runs: [{ jobs: [ship] }],
  });
  const said = (minutes: number, isAway: boolean, readAt: number) => {
    const now = countedAt(NOW + minutes * 60_000, isAway, readAt);
    return [
      leftWords(shipping, now),
      stepsLine(shipping, now)?.sentence,
      jobWords(ship, shipping, now),
    ];
  };
  const startedAt = clockText(ship.startedAt!, NOW);
  const atReading = [
    "about 4 min left",
    "Steps: Ship, running, 40 s.",
    `since ${startedAt}, 40 s`,
  ];

  test("stands at its last reading, minutes later too", () => {
    assert.deepStrictEqual(said(0, false, NOW), atReading);
    assert.deepStrictEqual(said(0, true, NOW), atReading);
    assert.deepStrictEqual(said(30, true, NOW), atReading);
  });

  test("counts on once the host answers again", () => {
    const [left, sentence, words] = said(3, false, NOW + 2 * 60_000);
    assert.strictEqual(left, "about 1 min left");
    assert.notStrictEqual(sentence, atReading[1]);
    assert.notStrictEqual(words, atReading[2]);
  });
});

describe("the steps of a deployment", () => {
  const BUILD: DeployJob = {
    name: "Build",
    state: "succeeded",
    startedAt: "2026-03-04T11:50:00Z",
    finishedAt: "2026-03-04T11:53:05Z",
  };
  const SHIP: DeployJob = {
    name: "Ship",
    state: "running",
    startedAt: "2026-03-04T11:59:20Z",
  };
  const CHECK: DeployJob = { name: "Check", state: "expected" };
  const lineOf = (...runs: DeployJob[][]) =>
    stepsLine(entry({ runs: runs.map((jobs) => ({ jobs })) }), NOW);

  test("stand around the one under way, in the order of the server", () => {
    const line = lineOf([BUILD, SHIP, CHECK]);
    const drawn = (steps: Step[]) =>
      steps.map(({ name, mark, time, note }) => [
        name,
        mark.drawing,
        time,
        note,
      ]);
    assert.ok(line);
    assert.deepStrictEqual(drawn(line.before), [["Build", "check", "3m", ""]]);
    assert.deepStrictEqual(drawn([line.current]), [
      ["Ship", "disc", "40s", ""],
    ]);
    assert.deepStrictEqual(drawn(line.after), [
      ["Check", "dotted", "", "expected"],
    ]);
    assert.strictEqual(
      line.sentence,
      "Steps: Build, succeeded, 3 min 5 s; Ship, running, 40 s; Check, expected.",
    );
  });

  test("say when their run was matched by guess, and only then", () => {
    const of = (...runs: { attachedBy: string; jobs: DeployJob[] }[]) =>
      stepsLine(entry({ runs }), NOW);
    const guessed = of({ attachedBy: "guess", jobs: [SHIP] });
    assert.strictEqual(guessed?.guess, "matched by guess");
    assert.strictEqual(
      guessed.sentence,
      "Steps, matched by guess: Ship, running, 40 s.",
    );
    const beside = of(
      { attachedBy: "commit", jobs: [SHIP] },
      { attachedBy: "guess", jobs: [BUILD] },
    );
    assert.strictEqual(beside?.guess, "");
    assert.strictEqual(
      beside.sentence,
      "Steps: Ship, running, 40 s. And 1 run more.",
    );
  });

  test("that have no room are numbered by their side", () => {
    assert.strictEqual(leftOutWords(0, "earlier"), "");
    assert.strictEqual(leftOutWords(1, "earlier"), "+1 earlier");
    assert.strictEqual(leftOutWords(2, "later"), "+2 later");
  });

  test("are not there where no jobs were read", () => {
    assert.strictEqual(lineOf(), null);
    const runs = [{ name: "Release", state: "running", stage: "staging" }];
    assert.strictEqual(stepsLine(entry({ runs }), NOW), null);
  });

  test("name the environment of a gate", () => {
    const gate = { ...SHIP, state: "waiting_approval" };
    const line = lineOf([{ ...gate, environment: "production" }]);
    assert.ok(line);
    assert.strictEqual(line.current.note, "awaiting approval: production");
    assert.strictEqual(line.current.time, "");
    assert.strictEqual(
      line.sentence,
      "Steps: Ship, awaiting approval of production.",
    );
    assert.strictEqual(lineOf([gate])?.current.note, "awaiting approval");
  });

  test("are those of the run that tells most, and the others are counted", () => {
    const failed = { ...BUILD, name: "Test", state: "failed" };
    const queued = { name: "Wait", state: "queued" };
    const leads = (...runs: DeployJob[][]) => lineOf(...runs)?.current.name;
    assert.strictEqual(leads([SHIP], [BUILD]), "Ship");
    assert.strictEqual(leads([SHIP], [queued]), "Ship");
    assert.strictEqual(leads([failed], [BUILD]), "Test");
    assert.strictEqual(leads([failed], [queued]), "Wait");
    assert.strictEqual(leads([SHIP], [BUILD, CHECK], [BUILD]), "Ship");
    assert.strictEqual(leads([BUILD], [{ ...BUILD, name: "Last" }]), "Last");
    assert.strictEqual(lineOf([SHIP])?.more, "");
    assert.strictEqual(lineOf([SHIP], [BUILD])?.more, "+1 run");
    const line = lineOf([SHIP], [BUILD], [BUILD]);
    assert.ok(line);
    assert.strictEqual(line.more, "+2 runs");
    assert.match(line.sentence, / And 2 runs more\.$/);
  });

  test("before an expected one, the last that ended is the current one", () => {
    assert.strictEqual(lineOf([BUILD, CHECK])?.current.name, "Build");
  });

  test("do not go on in an entry that is finished", () => {
    const finished = entry({
      finishedAt: "2026-03-04T11:59:30Z",
      runs: [{ jobs: [SHIP] }],
    });
    assert.strictEqual(stepsLine(finished, NOW)?.current.time, "10s");
  });

  test("have no time where the job did not work", () => {
    const skipped = { ...BUILD, state: "skipped" };
    assert.strictEqual(lineOf([skipped])?.current.time, "");
    const early = { ...SHIP, startedAt: "2026-03-04T12:00:09Z" };
    assert.strictEqual(lineOf([early])?.current.time, "");
  });

  test("a state that is not known is said as it is written", () => {
    const line = lineOf([{ name: "Ship", state: "resting" }]);
    assert.ok(line);
    assert.strictEqual(line.sentence, "Steps: Ship, resting.");
    assert.strictEqual(line.current.mark.drawing, "minus");
  });

  test("have their names cut by characters, but for the current one", () => {
    assert.strictEqual(cutTo("harbour", 7), "harbour");
    assert.strictEqual(cutTo("harbours", 7), "harbou…");
    const ships = "\u{1F6A2}".repeat(4);
    assert.strictEqual(cutTo(ships, 4), ships);
    assert.strictEqual(cutTo(ships, 3), "\u{1F6A2}\u{1F6A2}…");
    const long = "x".repeat(300);
    const gate = { state: "waiting_approval", environment: long };
    const line = lineOf([
      { ...BUILD, name: long },
      { name: long, ...gate },
      { ...CHECK, name: long },
    ]);
    assert.ok(line);
    assert.strictEqual(line.before[0].name.length, 40);
    assert.strictEqual(line.after[0].name.length, 40);
    assert.strictEqual(line.current.name, long);
    assert.strictEqual(line.current.note, "awaiting approval: " + long);
    assert.ok(
      line.sentence.includes(`; ${long}, awaiting approval of ${long}; `),
    );
  });

  test("are told in the sheet with their times, their step and their gate", () => {
    const clock = (at?: string) => clockText(at ?? "", NOW);
    assert.strictEqual(
      jobWords({ ...SHIP, step: "Upload" }, entry(), NOW),
      `since ${clock(SHIP.startedAt)}, 40 s · at step Upload`,
    );
    assert.strictEqual(
      jobWords({ ...BUILD, state: "failed", step: "Test" }, entry(), NOW),
      `${clock(BUILD.startedAt)} to ${clock(BUILD.finishedAt)}, 3 min 5 s · ` +
        "failed at step Test",
    );
    const gate = { state: "waiting_approval", environment: "production" };
    assert.strictEqual(
      jobWords({ name: "Ship", ...gate }, entry(), NOW),
      "waits for approval of production",
    );
    assert.strictEqual(jobWords(CHECK, entry(), NOW), "");
  });
});

test.each([
  ["commit", "matched by the merge commit"],
  ["replacement", "took the place of a cancelled run"],
  ["hub", "attached by the hub"],
  ["guess", "matched by guess"],
  ["tide", "tide"],
  [undefined, ""],
])("a run attached by %s says how it was matched", (attachedBy, words) => {
  const run = { name: "Release", ...(attachedBy && { attachedBy }) };
  assert.strictEqual(runWords(run, entry(), NOW), words);
});

test("a link goes to GitHub alone", () => {
  const url = "https://github.com/harbour/ferry-times/actions/runs/7";
  assert.strictEqual(githubUrl(url), url);
  for (const other of [
    undefined,
    "https://github.com.example/harbour",
    "http://github.com/harbour",
    "javascript:alert(1)",
  ])
    assert.strictEqual(githubUrl(other), null, other);
});

describe("where an entry stands on GitHub", () => {
  const at = "2026-03-04T10:42:00Z";
  const clock = clockText(at, NOW);
  const until = "2026-03-04T12:05:00Z";
  const untilClock = clockText(until, NOW);

  test.each<[string, DeployEntry["eta"], string]>([
    ["is rounded up", "2026-03-04T12:03:10Z", "about 4 min left"],
    ["has hours", "2026-03-04T13:05:00Z", "about 1 h 5 min left"],
    ["is gone once passed", "2026-03-04T12:00:00Z", ""],
    ["is not known", undefined, ""],
  ])("the time left %s", (_name, eta, words) => {
    assert.strictEqual(leftWords(entry({ eta }), NOW), words);
  });

  test.each<[DeployStanding, string]>([
    [{ kind: "not_merged" }, "the pull request is not merged"],
    [{ kind: "merged", at }, `merged ${clock}, no run under way yet`],
    [{ kind: "deploying", job: "Ship", at }, `Ship is running since ${clock}`],
    [{ kind: "deploying" }, "the runs are not finished"],
    [
      { kind: "gate", job: "Ship", environment: "production" },
      "Ship waits for approval of production",
    ],
    [{ kind: "gate" }, "a run waits for approval"],
    [{ kind: "failed", job: "Ship", at }, `Ship did not succeed ${clock}`],
    [{ kind: "failed" }, "a run did not succeed"],
    [{ kind: "done", at }, `all runs succeeded ${clock}`],
    [{ kind: "resting" }, "resting"],
  ])("is worded for %j", (standing, words) => {
    assert.deepStrictEqual(githubLines(entry({ standing }), NOW, NOW), [
      "GitHub: " + words,
    ]);
  });

  test("is said beside the state of the hub only where the server says they disagree", () => {
    const standing = { kind: "done", at };
    const told = entry({ state: "deploying", standing });
    assert.strictEqual(disagreement(told, NOW), null);
    assert.strictEqual(
      disagreement({ ...told, disagrees: true }, NOW),
      `The hub says deploying · GitHub: all runs succeeded ${clock}`,
    );
  });

  test("a first deployment does not claim to know all runs", () => {
    const first = entry({
      standing: { kind: "done", at },
      firstDeployment: true,
    });
    assert.deepStrictEqual(githubLines(first, NOW, NOW), [
      `GitHub: all runs found succeeded ${clock}`,
      "First deployment: no expected steps. Runs started by other runs may be missing until the " +
        "hub attaches them.",
    ]);
  });

  test("says what was merged, what was guessed and what may be another's", () => {
    const words = githubLines(
      entry({
        pull: { state: "merged", mergedAt: at, mergeCommit: "0123456789ab" },
        ambiguous: true,
        runs: [{ name: "Release", attachedBy: "guess" }],
      }),
      NOW,
      NOW,
    );
    assert.deepStrictEqual(words, [
      `Merged ${clock} as 0123456.`,
      "Runs matched by guess: their workflow was part of the last deployment and their commit " +
        "contains this merge.",
      "One of these runs may belong to another deployment.",
    ]);
  });

  test("has nothing to say without a reading", () => {
    assert.deepStrictEqual(githubLines(entry(), NOW, NOW), []);
    assert.strictEqual(notReadWords(entry(), NOW), null);
  });

  test.each<[NonNullable<DeployEntry["notRead"]>, string]>([
    [
      { why: "limit", until },
      `GitHub is not read until ${untilClock}: the hourly limit is nearly used.`,
    ],
    [
      { why: "limit" },
      "GitHub is not read for now: the hourly limit is nearly used.",
    ],
    [
      { why: "slowed", until },
      `GitHub is not read until ${untilClock}: it turned the last read away.`,
    ],
    [{ why: "refused" }, "GitHub refused the last read."],
    [{ why: "timeout" }, "GitHub did not answer the last read in time."],
    [{ why: "no_login" }, "GitHub is not read: the board has no login for it."],
    [{ why: "failed" }, "The last read of GitHub failed."],
    [{ why: "resting" }, "GitHub could not be read."],
  ])("says why it is not read: %j", (notRead, words) => {
    assert.strictEqual(notReadWords(entry({ notRead }), NOW), words);
  });

  test.each<[NonNullable<DeployEntry["notRead"]>, boolean]>([
    [{ why: "limit", until }, true],
    [{ why: "no_login" }, true],
    [{ why: "slowed", until }, true],
    [{ why: "slowed" }, false],
    [{ why: "refused" }, false],
    [{ why: "timeout" }, false],
    [{ why: "failed" }, false],
    [{ why: "resting" }, false],
  ])(
    "says in one place that it is not read, for %j above the lists: %s",
    (notRead, isAbove) => {
      const stopped = entry({ notRead });
      const words = notReadWords(stopped, NOW);
      assert.deepStrictEqual(
        [notReadOfAll([stopped], NOW), notReadOfRow(stopped, NOW)],
        isAbove ? [[words], null] : [[], words],
      );
    },
  );

  test.each<"limit" | "slowed">(["limit", "slowed"])(
    "says nothing of a pause (%s) once the time that it would name has passed",
    (why) => {
      const stopped = entry({ notRead: { why, until } });
      const end = Date.parse(until);
      assert.notStrictEqual(notReadWords(stopped, end - 1), null);
      assert.strictEqual(notReadWords(stopped, end), null);
      assert.deepStrictEqual(notReadOfAll([stopped], end), []);
      assert.strictEqual(notReadOfRow(stopped, end), null);
      assert.deepStrictEqual(githubLines(stopped, NOW, end), []);
    },
  );

  test("says above the lists each cause once, whoever carries it", () => {
    const limit = entry({ notRead: { why: "limit", until } });
    const login = entry({ notRead: { why: "no_login" } });
    const refused = entry({ notRead: { why: "refused" } });
    assert.deepStrictEqual(notReadOfAll([], NOW), []);
    assert.deepStrictEqual(notReadOfAll([entry(), refused], NOW), []);
    assert.deepStrictEqual(
      notReadOfAll([entry(), limit, refused, login, limit], NOW),
      [notReadWords(limit, NOW), notReadWords(login, NOW)],
    );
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

test.each<[DeployLine["kind"], DeployLine["state"], string, string, string]>([
  ["requested", "due", "Request", "not sent yet", ""],
  ["note_changed", "sent", "Changed note", "sent", ", not confirmed yet"],
  ["go_on", "confirmed", "Go on", "received", ""],
  ["called_off", "unconfirmed", "Call off", "sent", ", not confirmed"],
  ["ready_to_merge", "confirmed", "Ready to merge", "received", ""],
  ["gate_waiting", "sent", "Gate waiting", "sent", ", not confirmed yet"],
  ["run_failed", "unconfirmed", "Run failed", "sent", ", not confirmed"],
  ["finished", "due", "Finished", "not sent yet", ""],
  ["resting", "lost", "resting", "lost", ""],
])("a line %s that is %s is worded", (kind, state, what, before, after) => {
  const line = { kind, state, at: "2026-03-04T11:00:00Z" };
  assert.deepStrictEqual(lineWords(line), { what, before, after });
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

  test("takes its pull request out of the followed ones", () => {
    const asked = request(13);
    const followed = [13, 14].map((number) => ({
      url: request(number).url,
      owner: "harbour",
      repo: "ferry-times",
      number,
      waiting: [],
    }));
    const shown = withRequests(
      { entries: [], offers: [], followed },
      { [asked.url]: asked },
    );
    assert.deepStrictEqual(shown.followed, [followed[1]]);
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
