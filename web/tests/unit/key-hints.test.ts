import assert from "node:assert";
import { toChildArray } from "preact";
import type { VNode } from "preact";
import { test, vi } from "vitest";

/* The page's modules ask for the pointer as they load. */
vi.hoisted(() => vi.stubGlobal("matchMedia", () => ({ matches: true })));

import { KeyHints } from "../../src/components/key-hints.tsx";
import { usableShortcuts } from "../../src/components/page.tsx";
import type { PageSnapshot } from "../../src/components/page.tsx";

/* The keys listed for a session side by side with the given parts of the Control view on screen. */
function keysListed(shown: Partial<PageSnapshot["shown"]>): string[] {
  const snapshot = {
    arrangement: "desk",
    ready: true,
    shown: {
      overview: true,
      control: false,
      controlRail: false,
      sessionsRail: false,
      ...shown,
    },
    besideTerminal: false,
    places: null,
  } as unknown as PageSnapshot;
  const list = KeyHints(usableShortcuts({ snapshot, overview: null })!);
  return toChildArray(list.props.children).flatMap(
    (hint) => (hint as VNode<{ keys: string[] }>).props.keys,
  );
}

test("the shortcuts list names ] only for a session with a Control view, open or as its rail", () => {
  assert.ok(keysListed({ control: true }).includes("]"));
  assert.ok(keysListed({ controlRail: true }).includes("]"));
  const without = keysListed({});
  assert.ok(!without.includes("]"));
  assert.ok(without.includes("["));
});
