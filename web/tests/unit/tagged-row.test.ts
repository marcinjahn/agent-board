/* How a row of a grouped list draws and names the session tag, a pause and a silence, and what the
   label of a group says beside its number. */

import assert from "node:assert";
import { toChildArray } from "preact";
import type { ComponentChildren, VNode } from "preact";
import { test } from "vitest";

import { GroupLabel, ListRow } from "../../src/components/grouped-list.tsx";
import { Mark } from "../../src/components/marks.tsx";
import type { RowMark } from "../../src/rules/row-marks.ts";
import type { SessionTag } from "../../src/rules/session-tag.ts";

type Drawn = VNode<{
  class?: string;
  children?: ComponentChildren;
  mark?: RowMark;
  label?: string;
}>;

const elementsIn = (children: ComponentChildren): Drawn[] =>
  toChildArray(children).filter(
    (child): child is Drawn => typeof child === "object",
  );

/* The element and all below it, with what the components of the list among them draw. */
function everyPart(element: Drawn): Drawn[] {
  const drawnBy = element.type;
  const below =
    typeof drawnBy === "function" && (drawnBy as unknown) !== Mark
      ? (drawnBy as (props: object) => ComponentChildren)(element.props)
      : element.props.children;
  return [element, ...elementsIn(below).flatMap(everyPart)];
}

function buttonOf(row: Omit<Parameters<typeof ListRow>[0], "title">): Drawn {
  const item = ListRow({ title: "Count the atlases", ...row }) as Drawn;
  const [button] = elementsIn(item.props.children);
  assert.strictEqual(button?.type, "button");
  return button;
}

/* The classes of the row's button, and what it says to assistive technology alone. */
function drawn(tag: SessionTag | null, silenced = false) {
  const button = buttonOf({ tag, silenced });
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

test("a row has the bars and the crossed bell after its title, each with its name", () => {
  const signsOf = (row: { paused?: boolean; silenced?: boolean }) =>
    everyPart(buttonOf(row))
      .filter((part) => part.props.class === "grouped-signs")
      .flatMap(everyPart)
      .filter((part) => (part.type as unknown) === Mark)
      .map(({ props }) => [props.mark?.drawing, props.mark?.tone, props.label]);
  const bars = ["pause", "idle", "paused"];
  const bell = ["bell-off", "idle", "silenced"];
  assert.deepStrictEqual(signsOf({}), []);
  assert.deepStrictEqual(signsOf({ paused: true }), [bars]);
  assert.deepStrictEqual(signsOf({ silenced: true }), [bell]);
  assert.deepStrictEqual(signsOf({ paused: true, silenced: true }), [
    bars,
    bell,
  ]);
});

test("a silence is said once, by the bell and not also by hidden words", () => {
  assert.deepStrictEqual(drawn("teal", true).hidden, [", tagged teal"]);
});

test("the label of a group says quietly after its number how many are silenced", () => {
  const wordsOf = (label: Parameters<typeof GroupLabel>[0]) =>
    everyPart(GroupLabel(label) as Drawn)
      .filter(({ props }) => /^grouped-(number|aside)$/.test(props.class ?? ""))
      .map(({ props }) => [props.class, props.children]);
  assert.deepStrictEqual(
    wordsOf({
      id: "waiting",
      label: "Waiting for you",
      number: 0,
      aside: "· 2 silenced",
    }),
    [
      ["grouped-number", 0],
      ["grouped-aside", "· 2 silenced"],
    ],
  );
  assert.deepStrictEqual(
    wordsOf({ id: "running", label: "Running", number: 3 }),
    [["grouped-number", 3]],
  );
});
