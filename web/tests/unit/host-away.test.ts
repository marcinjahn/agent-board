/* The quiet line of a page whose host does not answer. */

import assert from "node:assert";
import { Fragment, toChildArray } from "preact";
import type { ComponentChildren, VNode } from "preact";
import { afterEach, beforeEach, test, vi } from "vitest";

import { Note } from "../../src/components/note.tsx";
import {
  AWAY_NOTE,
  awayLine,
  countedAt,
  keptAge,
  START_COMMAND,
} from "../../src/rules/host-away.ts";

const READ_AT = Date.parse("2026-01-01T12:00:00Z");
const MINUTE = 60000;

beforeEach(() => {
  vi.useFakeTimers();
  vi.setSystemTime(READ_AT);
});
afterEach(() => vi.useRealTimers());

/* The words with ordinary spaces. */
const plain = (words: string) => words.replaceAll("\u00a0", " ");

/* The text of the tree, with that of the components in it. */
function textOf(children: ComponentChildren): string {
  return toChildArray(children)
    .map((child) => {
      if (typeof child !== "object") return String(child);
      const { type, props } = child as VNode<{ children?: ComponentChildren }>;
      return textOf(
        typeof type === "function" && type !== Fragment
          ? (type as (of: typeof props) => ComponentChildren)(props)
          : props.children,
      );
    })
    .join("");
}

test("the note ends with the whole command, as it is to be typed", () => {
  assert.strictEqual(
    START_COMMAND,
    "systemctl --user start agent-board.service",
  );
  assert.strictEqual(textOf(Note({ text: AWAY_NOTE })), AWAY_NOTE);
});

test("the kept board's age goes on with the clock", () => {
  assert.strictEqual(plain(keptAge(READ_AT)), "Last read just now");
  vi.setSystemTime(READ_AT + 5 * MINUTE);
  assert.strictEqual(plain(keptAge(READ_AT)), "Last read 5 min ago");
  vi.setSystemTime(READ_AT + 150 * MINUTE);
  assert.strictEqual(plain(keptAge(READ_AT)), "Last read 2 h ago");
});

test("a board that was read has no age", () => {
  assert.strictEqual(keptAge(null), "");
});

test("what counts on a reading stands at it while the host is away, and goes on after", () => {
  const counted = (minutes: number, isAway: boolean, readAt: number | null) =>
    countedAt(READ_AT + minutes * MINUTE, isAway, readAt);
  assert.strictEqual(counted(0, true, READ_AT), READ_AT);
  assert.strictEqual(counted(5, true, READ_AT), READ_AT);
  /* The host answers again, with a reading of the seventh minute. */
  assert.strictEqual(
    counted(8, false, READ_AT + 7 * MINUTE),
    READ_AT + 8 * MINUTE,
  );
});

test("what was never read counts to the real time", () => {
  assert.strictEqual(countedAt(READ_AT, true, null), READ_AT);
});

test("the line says what does not answer and how old the page is, and nothing while all is well", () => {
  vi.setSystemTime(READ_AT + 5 * MINUTE);
  const line = (offline: boolean, keptFrom: number | null) => {
    const said = awayLine({ offline, keptFrom });
    return said && [said.words, plain(said.age)];
  };
  assert.strictEqual(line(false, null), null);
  assert.deepStrictEqual(line(true, null), ["Reconnecting…", ""]);
  assert.deepStrictEqual(line(false, READ_AT), ["", "Last read 5 min ago"]);
  assert.deepStrictEqual(line(true, READ_AT), [
    "Reconnecting…",
    " · Last read 5 min ago",
  ]);
});
