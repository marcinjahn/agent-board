import assert from "node:assert";
import { test } from "vitest";

import {
  markBesideCount,
  sessionMark,
  stateMark,
} from "../../src/rules/row-marks.ts";
import type { RowMark } from "../../src/rules/row-marks.ts";
import type { StateName } from "../../src/rules/session-state.ts";

const TONES: Record<StateName, string> = {
  waiting: "needs",
  blocked: "needs",
  error: "needs",
  working: "accent",
  quiet: "accent",
  starting: "accent",
  ending: "accent",
  finished: "good",
  your_turn: "idle",
  none: "idle",
  ended: "faint",
};

test("the mark of a state is amber only where the state itself waits for the user", () => {
  for (const [state, tone] of Object.entries(TONES))
    assert.strictEqual(stateMark(state as StateName).tone, tone, state);
});

test("the mark of a session's row is amber also where something waits beside the state", () => {
  assert.strictEqual(sessionMark("waiting", "working").tone, "needs");
  assert.strictEqual(sessionMark("running", "working").tone, "accent");
});

const DOT: RowMark = { drawing: "disc", tone: "accent" };
const RING: RowMark = { drawing: "small-ring", tone: "idle" };

const BESIDE_COUNT: Record<StateName, RowMark> = {
  waiting: RING,
  blocked: RING,
  error: RING,
  working: { ...DOT, working: true },
  quiet: DOT,
  starting: DOT,
  ending: DOT,
  finished: { drawing: "check", tone: "good" },
  your_turn: RING,
  none: RING,
  ended: { drawing: "small-ring", tone: "faint" },
};

test.each(Object.entries(BESIDE_COUNT))(
  "beside a count the mark of the state %s says what the session does and is not amber",
  (state, mark) => {
    assert.deepStrictEqual(markBesideCount(state as StateName), mark);
  },
);

test("a paused session has the two bars, whatever its state, and they are never amber", () => {
  for (const state of Object.keys(TONES))
    assert.deepStrictEqual(sessionMark("paused", state as StateName), {
      drawing: "pause",
      tone: "idle",
    });
});

test("silence takes the amber from the mark and leaves its drawing", () => {
  assert.deepStrictEqual(sessionMark("waiting", "blocked", true), {
    drawing: "block",
    tone: "idle",
  });
  assert.deepStrictEqual(
    sessionMark("running", "working", true),
    sessionMark("running", "working"),
  );
});
