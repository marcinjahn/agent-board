/* Changes to a signal that holds a record by key. The signal gets a new record, since a change
   inside the one it holds would go unnoticed. */

import type { Signal } from "@preact/signals";

export function put<Value>(
  signal: Signal<Record<string, Value>>,
  key: string,
  value: Value,
): void {
  const next = copyOf(signal.value);
  next[key] = value;
  signal.value = next;
}

export function drop<Value>(
  signal: Signal<Record<string, Value>>,
  key: string,
): void {
  const next = copyOf(signal.value);
  delete next[key];
  signal.value = next;
}

/* A record without a prototype stays one: there, no key is taken for a member every object has. */
function copyOf<Value>(record: Record<string, Value>): Record<string, Value> {
  return Object.assign(Object.create(Object.getPrototypeOf(record)), record);
}
