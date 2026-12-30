import assert from "node:assert";
import { test } from "vitest";

import { sessionMark, stateMark } from "../../src/rules/row-marks.ts";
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
