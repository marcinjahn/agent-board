import assert from "node:assert";
import { test } from "vitest";

import type {
  ChangedFile,
  FileDiff,
  TaskTimeline,
  TimelineLine,
} from "../../src/payloads.ts";
import {
  changedHead,
  editedHead,
  hasChangedSince,
  isChangedFileAnswer,
  isOnRequest,
  isPassing,
  isTaskChangesAnswer,
  kindWord,
  lineCounts,
  moreFilesText,
  NOT_SENT,
  pathParts,
  readingStatus,
  shownDiff,
  SWITCHED_OFF,
  unavailableText,
  whyNoDiff,
} from "../../src/rules/task-changes.ts";
import type { Reading } from "../../src/rules/task-changes.ts";
import sample from "../fixtures/payloads/task-changes.ts";
import timeline from "../fixtures/payloads/task-timeline.ts";

const file = (
  diff: FileDiff,
  more: Partial<ChangedFile> = {},
): ChangedFile => ({
  path: "src/numbat.ts",
  change: "modified",
  diff,
  ...more,
});

test("the head says what the agents edited, where that is known", () => {
  assert.strictEqual(editedHead(timeline, true), "edited 2 files so far");
  assert.strictEqual(editedHead(timeline, false), "edited 2 files");
  const notWhole: TaskTimeline = { ...timeline, callsNotKept: 3 };
  assert.strictEqual(editedHead(notWhole, true), "");
});

test("the head says git's count, and how many files are not in it", () => {
  const sum = { files: 7, added: 212, removed: 48, uncounted: 0 };
  assert.deepStrictEqual(changedHead(sum), {
    changed: {
      files: "7 changed",
      counts: { added: "+212", removed: "−48" },
    },
    notCounted: "",
  });
  assert.strictEqual(
    changedHead({ ...sum, uncounted: 2 }).notCounted,
    "2 not counted",
  );
});

test("the head has no count where no file has changed", () => {
  const sum = { files: 0, added: 0, removed: 0, uncounted: 0 };
  assert.deepStrictEqual(changedHead(sum), { changed: null, notCounted: "" });
});

test("every reason for no changes has its text", () => {
  const texts: [string, string | undefined, string][] = [
    ["notStarted", undefined, "Git could not be started on the host."],
    ["timedOut", undefined, "Reading the changes took too long."],
    ["failed", undefined, "The host could not read the changes."],
    ["cannotBeRead", undefined, "Its changes cannot be read."],
    ["cannotBeRead", "newer", "Its changes cannot be read."],
    [
      "cannotBeRead",
      "gitTooOld",
      "The host's git is too old to read the changes.",
    ],
    [
      "cannotBeRead",
      "privateDirectoryOpen",
      "The board's private directory is open to others, so nothing is read.",
    ],
    ["notRecorded", "nothingKnown", "Where its changes are is not known."],
    ["notRecorded", "commitNotFound", "Its commit was not found in its phase."],
    [
      "notRecorded",
      "commitAmbiguous",
      "Which commit is its own is not certain.",
    ],
    ["notRecorded", "baseNotRecorded", "Its base is not recorded."],
    ["notRecorded", "baseDoesNotFit", "Its base does not fit its commits."],
    ["notRecorded", undefined, "Its commit is not recorded."],
    ["notRecorded", "newer", "Its commit is not recorded."],
    [
      "hasConflict",
      undefined,
      "A commit has a conflict; the files are not listed.",
    ],
    ["switchedOff", undefined, "Switched off in the board's configuration."],
    ["busy", undefined, "The host is busy reading this repository."],
    ["newer", undefined, "The host could not read the changes."],
  ];
  for (const [kind, reason, text] of texts)
    assert.strictEqual(unavailableText({ kind, reason }), text);
});

test("only what may pass is worth another reading", () => {
  for (const kind of ["notStarted", "timedOut", "failed", "busy"])
    assert.ok(isPassing({ kind }), kind);
  for (const kind of [
    "cannotBeRead",
    "notRecorded",
    "hasConflict",
    "switchedOff",
    "newer",
  ])
    assert.ok(!isPassing({ kind }), kind);
});

test("a diff is there to unfold where it is shown or on request", () => {
  const shown = file({ state: "shown", text: "@@ -1 +1 @@" });
  assert.strictEqual(whyNoDiff(shown), null);
  assert.ok(!isOnRequest(shown));
  assert.deepStrictEqual(shownDiff(shown), { text: "@@ -1 +1 @@" });
  for (const state of ["folded", "onRequest"]) {
    assert.strictEqual(whyNoDiff(file({ state })), null);
    assert.ok(isOnRequest(file({ state })));
  }
});

test("every other file says why it has no diff", () => {
  const whys: [FileDiff, string][] = [
    [{ state: "tooLarge" }, "too large to show"],
    [
      { state: "binary", before: 12_000, after: 14_400 },
      "binary, 12 kB → 14 kB",
    ],
    [{ state: "binary", after: 9 }, "binary, 9 bytes"],
    [{ state: "binary", before: 1 }, "binary, 1 byte"],
    [{ state: "binary", after: 2_340_000 }, "binary, 2.3 MB"],
    [{ state: "binary" }, "binary"],
    [{ state: "notShown", reason: "denied" }, "not shown"],
    [
      { state: "notShown", reason: "filtered" },
      "not shown: a filter transforms this file",
    ],
    [{ state: "notShown", reason: "submodule" }, "not shown: a submodule"],
    [{ state: "notShown", reason: "conflict" }, "not shown: it has a conflict"],
    [{ state: "notShown", reason: "directory" }, "not shown: a directory"],
    [{ state: "notShown", reason: "notRead" }, "not shown: it was not read"],
    [{ state: "notShown", reason: "newer" }, "not shown"],
    [{ state: "notShown" }, "not shown"],
    [{ state: "newer" }, "not shown"],
    [{ state: "shown" }, "not shown"],
  ];
  for (const [diff, why] of whys)
    assert.strictEqual(whyNoDiff(file(diff)), why, JSON.stringify(diff));
});

test("a text that comes with another state than shown is not handed out", () => {
  for (const state of [
    "folded",
    "onRequest",
    "tooLarge",
    "binary",
    "notShown",
    "newer",
  ])
    assert.ok(!("text" in shownDiff(file({ state, text: "numbat" }))), state);
});

test("a file's row says its kind, its counts and its path in two parts", () => {
  const diff = { state: "shown" };
  const kinds = [
    ["added", "added"],
    ["deleted", "deleted"],
    ["renamed", "renamed"],
    ["typeChanged", "type changed"],
    ["modified", ""],
    ["newer", ""],
  ];
  for (const [change, word] of kinds)
    assert.strictEqual(kindWord(file(diff, { change })), word);
  assert.deepStrictEqual(lineCounts(file(diff, { added: 3, removed: 0 })), {
    added: "+3",
    removed: "−0",
  });
  assert.strictEqual(lineCounts(file(diff)), null);
  const none = { added: 0, removed: 0 };
  assert.strictEqual(
    lineCounts(file(diff, { change: "renamed", ...none })),
    null,
    "only its name has changed",
  );
  assert.ok(lineCounts(file(diff, { change: "renamed", ...none, added: 1 })));
  assert.ok(lineCounts(file(diff, { change: "added", ...none })));
  assert.deepStrictEqual(pathParts("web/src/numbat.ts"), {
    directory: "web/src/",
    name: "numbat.ts",
  });
  assert.deepStrictEqual(pathParts("numbat.ts"), {
    directory: "",
    name: "numbat.ts",
  });
});

test("the end of the list says how many files it leaves out", () => {
  assert.strictEqual(moreFilesText(40), "and 40 more files");
  assert.strictEqual(moreFilesText(1), "and 1 more file");
  assert.strictEqual(moreFilesText(0), "");
});

const line = (
  kind: string,
  minute: number,
  marks: string[] = [],
): TimelineLine => ({
  kind,
  at: new Date(Date.UTC(2026, 2, 2, 9, minute)).toISOString(),
  text: "a line",
  marks,
});

test("the files may have changed since with a new edit or a command that ended", () => {
  const known = [line("edit", 1), line("command", 2, ["running"])];
  const since = (...more: TimelineLine[]) =>
    hasChangedSince(known, [...known, ...more]);
  assert.ok(!since());
  assert.ok(since(line("edit", 3)));
  assert.ok(since(line("command", 3)));
  assert.ok(since(line("command", 3, ["failed"])));
  assert.ok(!since(line("command", 3, ["running"])));
  assert.ok(!since(line("command", 3, ["denied"])));
  assert.ok(!since(line("edit", 3, ["failed"])));
  assert.ok(!since(line("edit", 3, ["outsideWorkspace"])));
  assert.ok(!since(line("reads", 3), line("launch", 4)));
  assert.ok(
    hasChangedSince(known, [line("edit", 1), line("command", 2)]),
    "the command that was running has ended",
  );
  assert.ok(
    hasChangedSince(known, [{ ...line("edit", 1), count: 2 }]),
    "a line stands for one more edit",
  );
  assert.ok(
    !hasChangedSince(known, [line("edit", 0), ...known]),
    "a line from before those that were known",
  );
  assert.ok(hasChangedSince([], [line("edit", 1)]));
});

const known = [line("edit", 1)];
const newer = [...known, line("command", 2)];

const reading = (part: Partial<Reading> = {}): Reading => ({
  isUnfolded: true,
  request: "answered",
  isFirst: false,
  list: sample.changes,
  unavailable: null,
  knownLines: known,
  wasInProgress: false,
  ...part,
});

const lasting = (part: Partial<Reading> = {}) =>
  reading({ list: null, unavailable: { kind: "notRecorded" }, ...part });

const NOT_RECORDED = "Its commit is not recorded.";

for (const [step, isPhase] of [
  ["task", false],
  ["phase", true],
] as const) {
  const finished = { isPhase, inProgress: false, lines: known };
  const running = { ...finished, inProgress: true };

  test(`a ${step}'s list with a newer edit or command is said to have changed`, () => {
    const changed = { text: "Changed since", canReadAgain: true };
    const later = { ...finished, lines: newer };
    assert.deepStrictEqual(readingStatus(reading(), later), changed);
    const over = reading({ wasInProgress: true });
    assert.deepStrictEqual(readingStatus(over, later), changed);
  });

  test(`a ${step}'s list read while it was in progress says so once it is over`, () => {
    assert.deepStrictEqual(
      readingStatus(reading({ wasInProgress: true }), finished),
      { text: "Read while it was in progress", canReadAgain: true },
    );
  });

  test(`a ${step}'s lasting reason is offered to be read again once something is newer`, () => {
    assert.deepStrictEqual(
      readingStatus(lasting(), { ...finished, lines: newer }),
      { text: NOT_RECORDED, canReadAgain: true },
    );
  });

  test(`a ${step}'s lasting reason is offered to be read again once it is over`, () => {
    assert.deepStrictEqual(
      readingStatus(lasting({ wasInProgress: true }), finished),
      { text: NOT_RECORDED, canReadAgain: true },
    );
  });

  test(`where a ${step}'s changes are switched off, no reading is offered`, () => {
    const off = lasting({
      unavailable: { kind: "switchedOff" },
      wasInProgress: true,
    });
    for (const now of [finished, running, { ...finished, lines: newer }])
      assert.deepStrictEqual(readingStatus(off, now), {
        text: SWITCHED_OFF,
        canReadAgain: false,
      });
  });

  test(`with nothing newer and no end since, only a running phase's reading is offered again (${step})`, () => {
    /* A phase in progress can always be read again. */
    const list = { text: "", canReadAgain: isPhase };
    assert.deepStrictEqual(readingStatus(reading(), running), list);
    assert.deepStrictEqual(
      readingStatus(reading({ wasInProgress: true }), running),
      list,
    );
    assert.deepStrictEqual(readingStatus(reading(), finished), {
      text: "",
      canReadAgain: false,
    });
    assert.deepStrictEqual(readingStatus(lasting(), finished), {
      text: NOT_RECORDED,
      canReadAgain: false,
    });
    assert.deepStrictEqual(readingStatus(lasting(), running), {
      text: NOT_RECORDED,
      canReadAgain: isPhase,
    });
  });

  test(`a ${step}'s reading that failed or is on its way says so, also after its end`, () => {
    const over = { wasInProgress: true };
    assert.deepStrictEqual(
      readingStatus(reading({ ...over, request: "failed" }), finished),
      { text: NOT_SENT, canReadAgain: true },
    );
    assert.deepStrictEqual(
      readingStatus(
        lasting({ ...over, unavailable: { kind: "busy" } }),
        finished,
      ),
      { text: "The host is busy reading this repository.", canReadAgain: true },
    );
    assert.deepStrictEqual(
      readingStatus(reading({ ...over, request: "asked" }), finished),
      { text: "Reading the changes…", canReadAgain: true },
    );
  });

  test(`the button for a ${step}'s further reading stays while that runs, with or without a list`, () => {
    for (const asked of [reading, lasting])
      for (const isFirst of [true, false])
        assert.deepStrictEqual(
          readingStatus(asked({ request: "asked", isFirst }), running),
          { text: "Reading the changes…", canReadAgain: !isFirst },
        );
  });
}

test("only what has the parts of an answer is one", () => {
  const { changes } = sample;
  assert.ok(isTaskChangesAnswer(sample));
  assert.ok(isTaskChangesAnswer({ unavailable: { kind: "busy" } }));
  for (const reply of [
    null,
    "text",
    {},
    { unavailable: {} },
    { changes: {} },
    { changes: { ...changes, from: undefined } },
    { changes: { ...changes, files: [{ path: "a" }] } },
    { changes: { ...changes, sum: { files: 1 } } },
  ])
    assert.ok(!isTaskChangesAnswer(reply), JSON.stringify(reply));

  assert.ok(isChangedFileAnswer({ file: changes.files[0] }));
  assert.ok(isChangedFileAnswer({ unavailable: { kind: "busy" } }));
  for (const reply of [null, {}, { file: { path: "a" } }, { unavailable: 1 }])
    assert.ok(!isChangedFileAnswer(reply), JSON.stringify(reply));
});
