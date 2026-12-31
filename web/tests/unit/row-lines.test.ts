import assert from "node:assert";
import { afterEach, beforeEach, test, vi } from "vitest";

import * as ItemRules from "../../src/rules/item-rules.ts";
import type { StoredItem } from "../../src/rules/item-rules.ts";
import { partWords } from "../../src/rules/line-parts.ts";
import { dialogLine, itemLine } from "../../src/rules/row-lines.ts";
import type { RowLine } from "../../src/rules/row-lines.ts";

const NOW = Date.parse("2026-01-01T12:00:00Z");
const JUST_NOW = "2026-01-01T11:59:50Z";
const THREE_MINUTES_AGO = "2026-01-01T11:57:00Z";
const TWO_HOURS_AGO = "2026-01-01T10:00:00Z";
const THREE_HOURS_AGO = "2026-01-01T09:00:00Z";

beforeEach(() => {
  vi.useFakeTimers({ now: NOW });
});
afterEach(() => vi.useRealTimers());

const wordsOf = ({ parts }: RowLine) =>
  parts.map((part) => partWords(part, Date.now()).replaceAll("\u00a0", " "));

const words = (item: StoredItem, again = false) =>
  wordsOf(
    itemLine(item, ItemRules.answerDelivery(item, { live: true }), again),
  );

const options = [{ label: "Now" }, { label: "Later" }];
const done = { status: "done", resolvedAt: THREE_HOURS_AGO };

test("a decision says how many answers it has and whether one is recommended", () => {
  assert.deepStrictEqual(
    words({ kind: "decision", options, recommended: "Now" }),
    ["Decision", "2 answers, one recommended"],
  );
  assert.deepStrictEqual(words({ kind: "decision", options }), [
    "Decision",
    "2 answers",
  ]);
  assert.deepStrictEqual(words({ kind: "decision" }), [
    "Decision",
    "answer in your own words",
  ]);
});

test("an action says how many commands there are to run", () => {
  const commands = [{ text: "make one" }, { text: "make two" }];
  assert.deepStrictEqual(words({ kind: "action", commands }), [
    "Action",
    "2 commands to run",
  ]);
  assert.deepStrictEqual(
    words({ kind: "action", commands: commands.slice(1) }),
    ["Action", "1 command to run"],
  );
  assert.deepStrictEqual(words({ kind: "action" }), [
    "Action",
    "nothing to run",
  ]);
});

test("an item that is asked again says so after its kind", () => {
  assert.deepStrictEqual(words({ kind: "decision", options }, true), [
    "Decision",
    "asked again",
    "2 answers",
  ]);
  assert.deepStrictEqual(words({ kind: "action" }, true), [
    "Action",
    "asked again",
    "nothing to run",
  ]);
});

test("an open item with something given on it says how far that got", () => {
  const answered = {
    kind: "decision",
    options,
    user: { answer: "Now" },
    pending: true,
  };
  assert.deepStrictEqual(words({ ...answered, typed: "sending" }), [
    "Decision",
    "Sending.",
  ]);
  assert.deepStrictEqual(words({ ...answered, typed: "failed" }), [
    "Decision",
    "Could not deliver.",
  ]);
});

test("an unread report says when it came, and nothing of its text", () => {
  const report = { kind: "report", body: "## Result\n\nThe lamp is lit." };
  assert.deepStrictEqual(words({ ...report, createdAt: THREE_MINUTES_AGO }), [
    "Report",
    "came 3 min ago",
  ]);
  assert.deepStrictEqual(words({ ...report, createdAt: JUST_NOW }), [
    "Report",
    "came just now",
  ]);
  assert.deepStrictEqual(words({ ...report, updatedAt: THREE_MINUTES_AGO }), [
    "Report",
    "came 3 min ago",
  ]);
});

/* Of the user's zone, so that the time of day and the day read the same wherever the tests run. */
const local = (day: number, hour: number, minute: number) =>
  new Date(2025, 11, day, hour, minute).toISOString();

test("a read report says the time of day it was read, without saying that it is a report", () => {
  vi.setSystemTime(new Date(2025, 11, 30, 18, 0));
  const read = (resolvedAt: string) =>
    words({ kind: "report", status: "done", resolvedAt });
  assert.deepStrictEqual(read(local(30, 14, 2)), ["read 14:02"]);
  assert.deepStrictEqual(read(local(30, 0, 1)), ["read 00:01"]);
  assert.deepStrictEqual(read(local(29, 23, 59)), ["read 29 Dec"]);
  assert.deepStrictEqual(read(local(28, 14, 2)), ["read 28 Dec"]);
});

test("a replied report that is closed says when, what was said and what became of it", () => {
  vi.setSystemTime(new Date(2025, 11, 30, 18, 0));
  const replied = {
    kind: "report",
    status: "done",
    resolvedAt: local(30, 14, 2),
    user: { answer: "Thank you", at: local(29, 9, 0) },
  };
  assert.deepStrictEqual(words(replied), ["replied 14:02", "“Thank you”"]);
  assert.deepStrictEqual(words({ ...replied, typed: "delivered" }), [
    "replied 14:02",
    "“Thank you”",
    "Delivered.",
  ]);
  assert.deepStrictEqual(
    words({ ...replied, user: { answer: "a".repeat(40) } }),
    ["replied 14:02"],
  );
});

test("a report whose reply is on its way says when the reply was given", () => {
  vi.setSystemTime(new Date(2025, 11, 30, 18, 0));
  const sending = {
    kind: "report",
    pending: true,
    typed: "sending",
    user: { answer: "Thank you", at: local(30, 14, 2) },
  };
  assert.deepStrictEqual(words(sending), [
    "replied 14:02",
    "“Thank you”",
    "Sending.",
  ]);
});

test("a dropped report says when it was dropped", () => {
  vi.setSystemTime(new Date(2025, 11, 30, 18, 0));
  assert.deepStrictEqual(
    words({ kind: "report", status: "dropped", resolvedAt: local(28, 9, 0) }),
    ["dropped 28 Dec"],
  );
});

test("a finished decision says when it was answered or closed", () => {
  const answered = { kind: "decision", ...done, user: { answer: "Now" } };
  assert.deepStrictEqual(words(answered), [
    "Decision",
    "answered 3 h ago",
    "“Now”",
  ]);
  assert.deepStrictEqual(words({ ...answered, typed: "delivered" }), [
    "Decision",
    "answered 3 h ago",
    "“Now”",
    "Delivered.",
  ]);
  assert.deepStrictEqual(words({ kind: "decision", ...done }), [
    "Decision",
    "closed without an answer",
    "closed 3 h ago",
  ]);
});

test("a finished action, and something no longer waited for, say when they were done", () => {
  assert.deepStrictEqual(words({ kind: "action", ...done }), [
    "Action",
    "done 3 h ago",
  ]);
  assert.deepStrictEqual(
    words({ kind: "waiting", why: "The review is not done", ...done }),
    ["Waiting", "done 3 h ago"],
  );
});

test("a dropped item of any other kind says after its kind how long ago it was dropped", () => {
  for (const [kind, name] of [
    ["decision", "Decision"],
    ["action", "Action"],
    ["waiting", "Waiting"],
  ])
    assert.deepStrictEqual(words({ kind, ...done, status: "dropped" }), [
      name,
      "dropped 3 h ago",
    ]);
});

test("without a time that can be read the bare word stands", () => {
  for (const resolvedAt of [undefined, "soon"]) {
    const ended = { status: "done", resolvedAt };
    const user = { answer: "Now" };
    assert.deepStrictEqual(words({ kind: "action", ...ended }), [
      "Action",
      "done",
    ]);
    assert.deepStrictEqual(words({ kind: "report", ...ended }), ["read"]);
    assert.deepStrictEqual(words({ kind: "report", ...ended, user }), [
      "replied",
      "“Now”",
    ]);
    assert.deepStrictEqual(
      words({ kind: "report", ...ended, status: "dropped" }),
      ["dropped"],
    );
    assert.deepStrictEqual(words({ kind: "decision", ...ended, user }), [
      "Decision",
      "answered",
      "“Now”",
    ]);
    assert.deepStrictEqual(words({ kind: "decision", ...ended }), [
      "Decision",
      "closed without an answer",
    ]);
  }
  assert.deepStrictEqual(words({ kind: "report" }), ["Report", "came"]);
});

test("a quoted answer stands whole up to 40 characters, with what became of it, else not at all", () => {
  const quoted = (length: number, typed?: string) =>
    words({
      kind: "decision",
      ...done,
      typed,
      user: { answer: "a".repeat(length - "“”".length) },
    }).slice(2);
  assert.deepStrictEqual(quoted(40), ["“" + "a".repeat(38) + "”"]);
  assert.deepStrictEqual(quoted(41), []);
  const beside = 40 - "Delivered.".length;
  assert.deepStrictEqual(quoted(beside, "delivered"), [
    "“" + "a".repeat(beside - 2) + "”",
    "Delivered.",
  ]);
  assert.deepStrictEqual(quoted(beside + 1, "delivered"), ["Delivered."]);
});

test("something waited for says why, in plain words", () => {
  assert.deepStrictEqual(
    words({ kind: "waiting", why: "The **review** is [not done](#a)" }),
    ["The review is not done"],
  );
  assert.deepStrictEqual(words({ kind: "waiting", note: "Since Monday" }), [
    "Since Monday",
  ]);
});

test("a reason of more than 80 characters gives way to its first sentence, else to how long it lasts", () => {
  const waiting = { kind: "waiting", createdAt: TWO_HOURS_AGO };
  const sentence = (length: number) => "A" + "a".repeat(length - 2) + ".";
  assert.deepStrictEqual(words({ ...waiting, why: "a".repeat(80) }), [
    "a".repeat(80),
  ]);
  assert.deepStrictEqual(words({ ...waiting, why: "a".repeat(81) }), [
    "Waiting for 2 h",
  ]);
  assert.deepStrictEqual(
    words({ ...waiting, why: sentence(80) + " Then more." }),
    [sentence(80)],
  );
  assert.deepStrictEqual(
    words({ ...waiting, why: sentence(81) + " Then more." }),
    ["Waiting for 2 h"],
  );
  assert.deepStrictEqual(words({ kind: "waiting", why: "a".repeat(81) }), [
    "Waiting",
  ]);
  assert.deepStrictEqual(words(waiting), ["Waiting for 2 h"]);
});

test("a full stop within a sentence does not end it", () => {
  assert.deepStrictEqual(
    words({
      kind: "waiting",
      why: "The shop sends the labels, e.g. the blue ones. " + "a".repeat(60),
    }),
    ["Waiting"],
  );
  assert.deepStrictEqual(
    words({
      kind: "waiting",
      why: "The shop sends the labels, e.g. the blue ones. A" + "a".repeat(60),
    }),
    ["The shop sends the labels, e.g. the blue ones."],
  );
});

test("a pull request says its repository and state, and its checks while it is open", () => {
  const pr = { kind: "pr", repo: "acme/lamps", number: 7, checks: "passing" };
  const open = itemLine({ ...pr, prState: "approved" }, null, false);
  assert.strictEqual(open.ref, "acme/lamps#7");
  assert.deepStrictEqual(wordsOf(open), ["Approved", "Checks passing"]);
  const merged = itemLine({ ...pr, ...done, prState: "merged" }, null, false);
  assert.strictEqual(merged.ref, "acme/lamps#7");
  assert.deepStrictEqual(wordsOf(merged), ["Merged"]);
});

test("a dialog says that it waits in the terminal, and then how it ended", () => {
  const dialog = { id: "d", kind: "permission", tool: "Bash", subagent: true };
  assert.deepStrictEqual(wordsOf(dialogLine(dialog)), [
    "Waits in the terminal",
    "Asked by a subagent.",
  ]);
  assert.deepStrictEqual(
    wordsOf(dialogLine({ ...dialog, ended: { how: "approved" } })),
    ["Approved"],
  );
});
