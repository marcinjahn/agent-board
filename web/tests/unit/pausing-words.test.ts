import assert from "node:assert";
import { test } from "vitest";

import type { PauseAllReply, SessionControls } from "../../src/payloads.ts";
import {
  backgroundWords,
  noneAtWork,
  pauseAllName,
  pauseAllQuestion,
  pauseAllRefused,
  pauseAllReport,
  pauseAllWords,
  pauseTargetName,
  pressRefused,
  resumedStartRefused,
  silenceNotSaved,
  whyNotPausable,
  whyNotResumable,
} from "../../src/rules/pausing-words.ts";

const TRY_AGAIN = "That did not work. Try again.";
const NOT_ANSWERED =
  "The session did not answer, so nothing was sent. Try again.";

test.each([
  [409, "cannot_be_paused", "Cannot be paused from the board."],
  [409, "not_paused", ""],
  [
    409,
    "not_running",
    "It is not running any more. Press Resume again to start it.",
  ],
  [503, undefined, NOT_ANSWERED],
  [409, "something_newer", TRY_AGAIN],
  [500, undefined, TRY_AGAIN],
  [0, undefined, TRY_AGAIN],
])("a pause or resume refused with %s and the kind %s", (status, kind, words) =>
  assert.strictEqual(pressRefused({ status, kind }), words),
);

const NOT_RESUMABLE = [
  [
    "no_record",
    "The board has no record of where this session ran. In its directory, run Claude Code with --resume and the id below.",
  ],
  ["directory_gone", "Its directory is gone: /work/shop"],
  ["no_conversation", "Its conversation is no longer on this PC."],
  [
    "running",
    "Its Claude Code still runs, but the board has lost touch with it. End it in its terminal, then resume it here.",
  ],
  ["resuming", ""],
  ["something_newer", "It cannot be resumed from the board."],
] as const;

test.each(NOT_RESUMABLE)(
  "a session is not resumable, or its start is refused, for %s",
  (kind, words) => {
    const directory = "/work/shop";
    assert.strictEqual(
      whyNotResumable({
        pausable: false,
        why: "not_live",
        resumable: false,
        whyNotResumable: kind,
        directory,
      }),
      words,
    );
    assert.strictEqual(
      resumedStartRefused({ status: 409, kind }, directory),
      words,
    );
  },
);

test("a start is refused for the location, for a reason of the server's, or for none that is known", () => {
  assert.strictEqual(
    resumedStartRefused({ status: 409, kind: "other_location" }),
    "Its conversation can be opened only where it ran.",
  );
  for (const error of [
    "Could not be resumed: the window did not open",
    "the window did not open",
  ])
    assert.strictEqual(
      resumedStartRefused({ status: 503, error }),
      "Could not be resumed: the window did not open",
    );
  assert.strictEqual(resumedStartRefused({ status: 0 }), TRY_AGAIN);
  assert.strictEqual(resumedStartRefused({ status: 500 }), TRY_AGAIN);
});

test("a directory that is not known is not named", () => {
  assert.strictEqual(
    resumedStartRefused({ status: 409, kind: "directory_gone" }),
    "Its directory is gone.",
  );
});

test("nothing is said of a session that can be resumed, or that is live", () => {
  assert.strictEqual(
    whyNotResumable({ pausable: false, why: "not_live", resumable: true }),
    "",
  );
  assert.strictEqual(whyNotResumable({ pausable: true }), "");
});

test.each<[SessionControls, string]>([
  [
    { pausable: false, why: "not_launched" },
    "Cannot be paused from the board: not started with the launcher",
  ],
  [
    { pausable: false, why: "takes_no_messages" },
    "Cannot be paused from the board: its terminal takes no messages",
  ],
  [
    { pausable: false, why: "something_newer" },
    "Cannot be paused from the board.",
  ],
  [{ pausable: false, why: "not_live" }, ""],
  [{ pausable: true }, ""],
])("why a session is not pausable: %o", (controls, words) =>
  assert.strictEqual(whyNotPausable(controls), words),
);

test("a silence or a Pause all that failed can be tried again", () => {
  assert.strictEqual(
    silenceNotSaved(),
    "That change was not saved. Try again.",
  );
  assert.strictEqual(pauseAllRefused(), TRY_AGAIN);
});

test("Pause all names and asks for the number of sessions at work", () => {
  assert.strictEqual(pauseAllName(4, null), "Pause all (4)");
  assert.strictEqual(pauseAllName(null, null), "Pause all");
  assert.strictEqual(pauseAllQuestion(1, null), "Pause 1 working session?");
  assert.strictEqual(pauseAllQuestion(4, null), "Pause 4 working sessions?");
  assert.strictEqual(pauseTargetName(null), "All sessions");
  assert.strictEqual(noneAtWork(null), "No session is working");
});

test("with a session tag as the target the names and the question say the tag", () => {
  assert.strictEqual(pauseTargetName("teal"), "Teal");
  assert.strictEqual(pauseAllWords("teal"), "Pause Teal");
  assert.strictEqual(pauseAllName(2, "teal"), "Pause Teal (2)");
  assert.strictEqual(pauseAllName(null, "teal"), "Pause Teal");
  assert.strictEqual(noneAtWork("teal"), "No session tagged teal is working");
  assert.strictEqual(
    pauseAllQuestion(1, "teal"),
    "Pause 1 working session tagged teal?",
  );
  assert.strictEqual(
    pauseAllQuestion(2, "teal"),
    "Pause 2 working sessions tagged teal?",
  );
});

test("background tasks are counted", () => {
  assert.strictEqual(backgroundWords(1), "1 background task still runs");
  assert.strictEqual(backgroundWords(2), "2 background tasks still run");
});

function sessions(...titles: (string | null)[]) {
  return titles.map((title, at) => ({ sid: "s" + at, title }));
}

function notReached(kind: string, ...titles: (string | null)[]) {
  return sessions(...titles).map((one) => ({ ...one, reason: "", kind }));
}

const NOBODY: PauseAllReply = {
  asked: [],
  held: [],
  notReached: [],
  leftAlone: { idle: 0, alreadyPaused: 0, cannotBePaused: 0, starting: 0 },
};

test("the report of Pause all says one of each in its order", () => {
  assert.deepStrictEqual(
    pauseAllReport(
      {
        asked: sessions("Shop"),
        held: sessions("Harbor"),
        notReached: [
          ...notReached("something_newer", "Library"),
          ...notReached("not_saved", "Orchard"),
          ...notReached("not_answering", "Bakery"),
        ],
        leftAlone: {
          idle: 1,
          alreadyPaused: 5,
          cannotBePaused: 1,
          starting: 6,
        },
      },
      null,
    ),
    [
      "1 asked to pause.",
      "1 waits for a question: Harbor.",
      "1 did not answer: Bakery.",
      "1 could not be saved, so it was not asked: Orchard.",
      "1 could not be reached: Library.",
      "1 cannot be paused from the board.",
      "1 idle session was left alone.",
    ],
  );
});

test("the report of Pause all counts several and names at most three", () => {
  assert.deepStrictEqual(
    pauseAllReport(
      {
        asked: sessions("A", "B", "C", "D"),
        held: sessions("Harbor", null),
        notReached: [
          ...notReached("not_answering", "A", "B", "C"),
          ...notReached("not_saved", "A", "B", "C", "D", "E"),
          ...notReached("something_newer", "A", "B"),
        ],
        leftAlone: {
          idle: 3,
          alreadyPaused: 0,
          cannotBePaused: 2,
          starting: 0,
        },
      },
      null,
    ),
    [
      "4 asked to pause.",
      "2 wait for a question: Harbor, Untitled session.",
      "3 did not answer: A, B, C.",
      "5 could not be saved, so they were not asked: A, B, C and 2 more.",
      "2 could not be reached: A, B.",
      "2 cannot be paused from the board.",
      "3 idle sessions were left alone.",
    ],
  );
});

test("with nobody asked, held or unreached no session is working", () => {
  const leftAlone = {
    idle: 3,
    alreadyPaused: 1,
    cannotBePaused: 2,
    starting: 1,
  };
  assert.deepStrictEqual(pauseAllReport({ ...NOBODY, leftAlone }, null), [
    "No session is working.",
  ]);
  assert.deepStrictEqual(
    pauseAllReport({ ...NOBODY, held: sessions("Harbor") }, null),
    ["1 waits for a question: Harbor."],
  );
});

test("the report of a pause by session tag begins with the tag, or says that none is working", () => {
  const leftAlone = {
    idle: 1,
    alreadyPaused: 1,
    cannotBePaused: 2,
    starting: 0,
  };
  assert.deepStrictEqual(
    pauseAllReport(
      { ...NOBODY, asked: sessions("Shop"), leftAlone },
      "teal",
    ),
    [
      "Sessions tagged teal:",
      "1 asked to pause.",
      "2 cannot be paused from the board.",
      "1 idle session was left alone.",
    ],
  );
  assert.deepStrictEqual(pauseAllReport({ ...NOBODY, leftAlone }, "teal"), [
    "No session tagged teal is working.",
  ]);
});
