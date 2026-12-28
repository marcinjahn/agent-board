/* What the page says in place of a session. */

import assert from "node:assert";
import { toChildArray } from "preact";
import type { ComponentChildren, VNode } from "preact";
import { afterEach, beforeEach, test, vi } from "vitest";

import { SESSION_GROUPS } from "../../src/rules/session-groups.ts";

beforeEach(() => {
  vi.resetModules();
  vi.stubGlobal("document", {
    querySelector: () => ({ getAttribute: () => "desk" }),
  });
  vi.doMock("../../src/components/place-switch.tsx", () => ({
    PlaceSwitch: () => null,
  }));
});

afterEach(() => {
  vi.unstubAllGlobals();
  vi.doUnmock("../../src/components/place-switch.tsx");
});

/* The words of a tree of plain elements. */
function wordsOf(children: ComponentChildren): string {
  return toChildArray(children)
    .map((child) =>
      typeof child === "object"
        ? wordsOf(
            (child as VNode<{ children?: ComponentChildren }>).props.children,
          )
        : String(child),
    )
    .join("");
}

test("a board whose sessions have all ended names the group that holds them", async () => {
  const { PageStateText } =
    await import("../../src/components/page-states.tsx");
  const words = wordsOf(PageStateText({ state: "all-ended" }));

  const ended = SESSION_GROUPS.find(({ name }) => name === "ended");
  assert.ok(ended);
  assert.ok(
    words.includes(`Press “${ended.label}” in the sessions list`),
    words,
  );
  assert.doesNotMatch(words, /button|Bring them back/);
});
