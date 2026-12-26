import assert from "node:assert";
import { test } from "vitest";

import { NAMES, carryOver } from "../../src/rules/storage-carry-over.ts";

function storage(entries: Record<string, string>) {
  const values = new Map<string, string>(Object.entries(entries));
  return {
    values,
    read: (key: string) => (values.has(key) ? values.get(key)! : null),
    write: (key: string, value: string) => values.set(key, value),
  };
}

function contents({ values }: { values: Map<string, string> }) {
  return Object.fromEntries(values);
}

test("every remembered value is copied and its old key is left", () => {
  const old = Object.fromEntries(
    NAMES.map((name) => [`session-board.${name}`, `value of ${name}`]),
  );
  const stored = storage(old);

  carryOver(stored.read, stored.write);

  assert.deepStrictEqual(contents(stored), {
    ...old,
    ...Object.fromEntries(
      NAMES.map((name) => [`agent-board.${name}`, `value of ${name}`]),
    ),
    "agent-board.carried-over": "yes",
  });
});

test("only the keys there are values for are written", () => {
  const stored = storage({ "session-board.terminal": "closed" });

  carryOver(stored.read, stored.write);

  assert.deepStrictEqual(contents(stored), {
    "session-board.terminal": "closed",
    "agent-board.terminal": "closed",
    "agent-board.carried-over": "yes",
  });
});

test("a value stored under the new key is not copied over", () => {
  const entries = {
    "session-board.split": "0.4",
    "agent-board.split": "0.6",
    "session-board.views": "{}",
    "agent-board.views": "",
  };
  const stored = storage(entries);

  carryOver(stored.read, stored.write);

  assert.deepStrictEqual(contents(stored), {
    ...entries,
    "agent-board.carried-over": "yes",
  });
});

test("a second run changes nothing", () => {
  const stored = storage({ "session-board.sessions": "300" });

  carryOver(stored.read, stored.write);
  stored.values.set("session-board.sessions", "400");
  carryOver(stored.read, stored.write);

  assert.strictEqual(stored.values.get("agent-board.sessions"), "300");
});

test("a value removed after the copying does not come back", () => {
  const stored = storage({ "session-board.turn-notifications": "on" });

  carryOver(stored.read, stored.write);
  stored.values.delete("agent-board.turn-notifications");
  carryOver(stored.read, stored.write);

  assert.strictEqual(
    stored.values.has("agent-board.turn-notifications"),
    false,
  );
});

test("a storage that refuses is survived", () => {
  const refuse = () => {
    throw new Error("refused");
  };
  const stored = storage({
    "session-board.views": "{}",
    "session-board.split": "0.4",
  });

  assert.doesNotThrow(() => carryOver(refuse, refuse));
  carryOver(stored.read, (key, value) => {
    if (key === "agent-board.views") refuse();
    stored.write(key, value);
  });

  assert.strictEqual(stored.values.get("agent-board.split"), "0.4");
  assert.strictEqual(stored.values.has("agent-board.views"), false);
});
