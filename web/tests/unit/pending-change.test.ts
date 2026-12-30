import assert from "node:assert";
import { test } from "vitest";

import type { Item } from "../../src/payloads.ts";
import { answerDelivery } from "../../src/rules/item-rules.ts";
import { changed, endedBy } from "../../src/rules/pending-change.ts";
import type { Patch } from "../../src/rules/pending-change.ts";

const EARLIER = "2026-01-01T10:00:00Z";
const NOW = "2026-01-01T12:00:00Z";
const LIVE = { live: true };

function item(more: Partial<Item> = {}): Item {
  return {
    id: "shelves",
    kind: "action",
    title: "Label the shelves",
    ...more,
  } as Item;
}

const after = (before: Item, patch: Patch) =>
  changed(before, { patch, at: NOW, answeredAt: null });

test("a tick and an answer are the user's, made now and on their way to the session", () => {
  const cases = [
    { kind: "action", patch: { done: true } },
    { kind: "decision", patch: { answer: "Four weeks" } },
    { kind: "report", patch: { answer: "Thanks" } },
  ] as const;
  for (const { kind, patch } of cases) {
    const before = item({ kind, typed: "failed" });
    const shown = after(before, patch);
    assert.deepStrictEqual(shown, {
      ...item({ kind }),
      user: { ...patch, at: NOW },
      pending: true,
    });
    assert.deepStrictEqual(
      before,
      item({ kind, typed: "failed" }),
      "the board's own item stays",
    );
    assert.match(answerDelivery(shown, LIVE)?.text ?? "", /^Sending/);
  }
});

test("an action whose tick is removed waits for the user again and has nothing to deliver", () => {
  const ticked = item({
    user: { done: true, at: EARLIER },
    pending: true,
    typed: "failed",
  });
  const shown = after(ticked, { done: false });
  assert.deepStrictEqual(shown, { ...item(), user: { done: false } });
  assert.strictEqual(answerDelivery(shown, LIVE), null);
});

test("a decision closed without an answer is done and says who closed it", () => {
  assert.deepStrictEqual(
    after(item({ kind: "decision", note: "Ask soon." }), { close: true }),
    {
      ...item({ kind: "decision" }),
      note: "closed by the user",
      status: "done",
      resolvedAt: NOW,
      updatedAt: NOW,
    },
  );
});

test("a report closed as read is done, and one whose reply arrived goes on saying so", () => {
  const read = { status: "done", resolvedAt: NOW, updatedAt: NOW };
  const report = item({ kind: "report" });
  assert.deepStrictEqual(after(report, { close: true }), {
    ...report,
    ...read,
  });

  const replied = { ...report, user: { answer: "Thanks", at: EARLIER } };
  assert.deepStrictEqual(
    after({ ...replied, typed: "delivered" }, { close: true }),
    {
      ...replied,
      ...read,
      typed: "delivered",
    },
  );
  assert.deepStrictEqual(
    after({ ...replied, pending: true, typed: "failed" }, { close: true }),
    {
      ...replied,
      ...read,
    },
  );
});

test("an answer sent again keeps its words and its time", () => {
  const user = { answer: "Four weeks", at: EARLIER };
  const shown = after(item({ kind: "decision", user, typed: "unconfirmed" }), {
    sendAgain: true,
  });
  assert.deepStrictEqual(shown, {
    ...item({ kind: "decision" }),
    user,
    pending: true,
  });
  assert.match(answerDelivery(shown, LIVE)?.text ?? "", /^Sending/);
});

test("only a read that started after the write was answered ends a change", () => {
  const change = { patch: { done: true }, at: NOW };
  assert.strictEqual(endedBy({ ...change, answeredAt: null }, 9), false);
  assert.strictEqual(endedBy({ ...change, answeredAt: 4 }, 3), false);
  assert.strictEqual(endedBy({ ...change, answeredAt: 4 }, 4), false);
  assert.strictEqual(endedBy({ ...change, answeredAt: 4 }, 5), true);
});
