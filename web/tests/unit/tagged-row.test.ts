/* How a row of a grouped list draws and names the session tag. */

import assert from "node:assert";
import { toChildArray } from "preact";
import type { ComponentChildren, VNode } from "preact";
import { test } from "vitest";

import { ListRow } from "../../src/components/grouped-list.tsx";
import type { SessionTag } from "../../src/rules/session-tag.ts";

type Drawn = VNode<{ class?: string; children?: ComponentChildren }>;

const elementsIn = (children: ComponentChildren): Drawn[] =>
  toChildArray(children).filter(
    (child): child is Drawn => typeof child === "object",
  );

/* The classes of the row's button, and what it says to assistive technology alone. */
function drawn(tag: SessionTag | null) {
  const item = ListRow({ title: "Count the atlases", tag }) as Drawn;
  const [button] = elementsIn(item.props.children);
  assert.strictEqual(button?.type, "button");
  return {
    classes: (button.props.class ?? "").split(" "),
    hidden: elementsIn(button.props.children)
      .filter((part) => part.props.class === "visually-hidden")
      .map((part) => part.props.children),
  };
}

test("a tagged row has the tag edge in its colour and says the tag last", () => {
  assert.deepStrictEqual(drawn("teal"), {
    classes: ["grouped-row", "tag-edge", "tag-teal"],
    hidden: [", tagged teal"],
  });
});

test("an untagged row has no edge and says nothing of a tag", () => {
  assert.deepStrictEqual(drawn(null), {
    classes: ["grouped-row"],
    hidden: [],
  });
});
