import assert from "node:assert";
import { test } from "vitest";

import {
  chosenLocation,
  onlyLocationWords,
  resumeSheetStands,
  startChoiceOf,
  startRefusal,
  whatWillHappen,
} from "../../src/rules/resume-sheet.ts";

const BOTH = {
  pausable: false,
  resumable: true,
  location: "host" as const,
  locations: ["host" as const, "cage" as const],
};

const ENDED = {
  session: { live: false },
  controls: BOTH,
  underWay: false,
  refusal: "",
};

test("a cage mode is sent for a cage only", () => {
  assert.deepStrictEqual(startChoiceOf("host", "plan"), { location: "host" });
  assert.deepStrictEqual(startChoiceOf("cage", "plan"), {
    location: "cage",
    mode: "plan",
  });
  assert.deepStrictEqual(startChoiceOf("cage", ""), { location: "cage" });
  assert.strictEqual(startChoiceOf(undefined, "plan"), undefined);
});

test("a start says whether to open a window only where it was asked", () => {
  assert.deepStrictEqual(startChoiceOf("host", "plan", false), {
    location: "host",
    window: false,
  });
  assert.deepStrictEqual(startChoiceOf("cage", "plan", true), {
    location: "cage",
    mode: "plan",
    window: true,
  });
  assert.strictEqual(startChoiceOf(undefined, "plan", false), undefined);
});

test("the location it ran in is chosen until another is picked", () => {
  assert.strictEqual(chosenLocation(BOTH, null), "host");
  assert.strictEqual(chosenLocation(BOTH, "cage"), "cage");
  assert.strictEqual(
    chosenLocation({ ...BOTH, locations: ["cage"] }, null),
    "cage",
  );
});

test("one location is a line, two are a choice", () => {
  assert.strictEqual(onlyLocationWords(["cage"]), "Runs in a cage, as it was");
  assert.strictEqual(
    onlyLocationWords(["host"]),
    "Runs on the host, as it was",
  );
  assert.strictEqual(onlyLocationWords(["host", "cage"]), "");
});

test("the sheet closes by itself over a session it cannot resume", () => {
  assert.strictEqual(resumeSheetStands(ENDED), true);
  for (const gone of [
    { session: { live: true } },
    { session: undefined },
    { controls: undefined },
    { controls: { pausable: false, resumable: false } },
  ])
    assert.strictEqual(resumeSheetStands({ ...ENDED, ...gone }), false);
});

test("a start on its way or refused keeps the sheet, a live session does not", () => {
  const taken = { ...ENDED, controls: { pausable: false } };
  for (const kept of [{ underWay: true }, { refusal: "Its directory is gone" }])
    assert.strictEqual(resumeSheetStands({ ...taken, ...kept }), true);
  assert.strictEqual(
    resumeSheetStands({ ...taken, underWay: true, session: { live: true } }),
    false,
  );
});

test("only a start that was not made is told as refused", () => {
  const outcome = { standing: "", ok: false, words: "That did not work." };
  assert.strictEqual(
    startRefusal({ ...outcome, press: "start" }),
    "That did not work.",
  );
  assert.strictEqual(startRefusal({ ...outcome, press: "pause" }), "");
  assert.strictEqual(
    startRefusal({ ...outcome, press: "start", ok: true }),
    "",
  );
  assert.strictEqual(startRefusal(undefined), "");
});

test("what will happen says whether a paused session is told to carry on", () => {
  assert.strictEqual(
    whatWillHappen(false),
    "Claude Code starts again on this conversation. Nothing is typed into it.",
  );
  assert.strictEqual(
    whatWillHappen(true),
    "Claude Code starts again on this conversation. Then it is told to carry on.",
  );
});
