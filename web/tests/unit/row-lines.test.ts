import assert from "node:assert";
import { test } from "vitest";

import * as ItemRules from "../../src/rules/item-rules.ts";
import type { StoredItem } from "../../src/rules/item-rules.ts";
import { dialogLine, itemLine } from "../../src/rules/row-lines.ts";

const text = (item: StoredItem, again = false) =>
  itemLine(item, ItemRules.answerDelivery(item, { live: true }), again).text;

const options = [{ label: "Now" }, { label: "Later" }];

test("a decision says how many answers it has and whether one is recommended", () => {
  assert.strictEqual(
    text({ kind: "decision", options, recommended: "Now" }),
    "Decision · 2 answers, one recommended",
  );
  assert.strictEqual(
    text({ kind: "decision", options }),
    "Decision · 2 answers",
  );
  assert.strictEqual(
    text({ kind: "decision" }),
    "Decision · answer in your own words",
  );
});

test("an action says how many commands there are to run", () => {
  const commands = [{ text: "make one" }, { text: "make two" }];
  assert.strictEqual(
    text({ kind: "action", commands }),
    "Action · 2 commands to run",
  );
  assert.strictEqual(
    text({ kind: "action", commands: commands.slice(1) }),
    "Action · 1 command to run",
  );
  assert.strictEqual(text({ kind: "action" }), "Action · nothing to run");
});

test("a report begins with its first words, without their Markdown", () => {
  assert.strictEqual(
    text({
      kind: "report",
      body: "## Result\n\nThe **lamp** is [lit](https://example.com).",
    }),
    "Report · Result The lamp is lit.",
  );
});

test("an item that is asked again says so", () => {
  assert.strictEqual(
    text({ kind: "decision", options }, true),
    "Decision · asked again · 2 answers",
  );
});

test("an answered item says how far the answer got", () => {
  const answered = {
    kind: "decision",
    options,
    user: { answer: "Now" },
    pending: true,
  };
  assert.strictEqual(
    text({ ...answered, typed: "sending" }),
    "Decision · Sending.",
  );
  assert.strictEqual(
    text({ ...answered, typed: "failed" }),
    "Decision · Could not deliver.",
  );
  assert.strictEqual(
    text({ ...answered, status: "done", typed: "delivered" }),
    "Decision · answered “Now” · Delivered.",
  );
});

test("a closed item says how it ended", () => {
  assert.strictEqual(text({ kind: "action", status: "done" }), "Action · done");
  assert.strictEqual(
    text({ kind: "action", status: "dropped" }),
    "Action · dropped",
  );
  assert.strictEqual(
    text({ kind: "decision", status: "done" }),
    "Decision · closed without an answer",
  );
  assert.strictEqual(text({ kind: "report", status: "done" }), "Report · read");
});

test("a pull request says its repository and state, and its checks while it is open", () => {
  const pr = { kind: "pr", repo: "acme/lamps", number: 7, checks: "passing" };
  assert.deepStrictEqual(
    itemLine({ ...pr, prState: "approved" }, null, false),
    {
      ref: "acme/lamps#7",
      text: "Approved · Checks passing",
    },
  );
  assert.deepStrictEqual(itemLine({ ...pr, prState: "merged" }, null, false), {
    ref: "acme/lamps#7",
    text: "Merged",
  });
});

test("something waited for says why", () => {
  assert.strictEqual(
    text({ kind: "waiting", why: "The review is not done" }),
    "The review is not done",
  );
  assert.strictEqual(
    text({ kind: "waiting", note: "Since Monday" }),
    "Since Monday",
  );
});

test("a dialog says that it waits in the terminal, and then how it ended", () => {
  const dialog = { id: "d", kind: "permission", tool: "Bash", subagent: true };
  assert.strictEqual(
    dialogLine(dialog).text,
    "Waits in the terminal · Asked by a subagent.",
  );
  assert.strictEqual(
    dialogLine({ ...dialog, ended: { how: "approved" } }).text,
    "Approved",
  );
});
