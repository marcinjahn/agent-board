/* What the message box that sends through the server says and offers. */

import assert from "node:assert";
import fs from "node:fs";
import path from "node:path";
import { toChildArray } from "preact";
import type { ComponentChildren, VNode } from "preact";
import type * as Hooks from "preact/hooks";
import { afterEach, beforeEach, expect, test, vi } from "vitest";

import type {
  MessageBoxProps,
  MessageSender,
} from "../../src/components/message-box.tsx";
import { NOT_REACHED } from "../../src/host-reached.ts";
import type { Session } from "../../src/payloads.ts";
import * as BoardStore from "../../src/stores/board.ts";
import { SCRIPTS, STYLES } from "./page-files.js";

const opened: string[] = [];

vi.mock("../../src/control-opening.ts", () => ({
  openControlOf: (sid: string) => void opened.push(sid),
}));
vi.mock("../../src/message-delivery.ts", () => ({
  isBlank: () => false,
  sendDraft: () => {},
  sendAgain: () => {},
}));
/* The components are called as functions, outside any render. */
vi.mock("preact/hooks", async (original) => ({
  ...(await original<typeof Hooks>()),
  useImperativeHandle: () => {},
  useLayoutEffect: () => {},
  useMemo: (make: () => unknown) => make(),
  useRef: (current: unknown) => ({ current }),
}));

const { DeliveryBox } = await import("../../src/components/delivery-box.tsx");
const { MessageBox, PictureButton } =
  await import("../../src/components/message-box.tsx");
const { OpenControl, SentMessages } =
  await import("../../src/components/sent-messages.tsx");
const { draftOf, sent } = await import("../../src/stores/messages.ts");

const SESSION: Session = {
  id: "a",
  needsYou: 0,
  live: true,
  controllable: true,
  items: [],
  takesMessages: true,
};

beforeEach(() => {
  opened.length = 0;
  BoardStore.phase.value = "ready";
  BoardStore.offline.value = false;
});
afterEach(() => void (draftOf("a").value = ""));

type Node = VNode<Partial<MessageBoxProps> & { children?: ComponentChildren }>;

/* The elements and the texts of the tree, without what other components draw. */
function partsOf(children: ComponentChildren): (Node | string)[] {
  return toChildArray(children).flatMap((child) =>
    typeof child === "object"
      ? [child as Node, ...partsOf((child as Node).props.children)]
      : [String(child)],
  );
}

function shown(fields: Partial<Session> = {}) {
  const parts = partsOf(
    DeliveryBox({
      session: { ...SESSION, ...fields },
      bounds: () => ({ grows: "focus" }),
    }),
  );
  const elements = parts.filter((part) => typeof part === "object");
  const drawn = (component: unknown) =>
    elements.find(({ type }) => type === component);
  return {
    box: drawn(MessageBox)?.props,
    text: parts.filter((part) => typeof part === "string").join(""),
    offersControl: !!drawn(OpenControl),
    listsSent: !!drawn(SentMessages),
  };
}

test("text for the terminal is not sent, and the box says where it goes", () => {
  assert.strictEqual(shown().box?.sends, true);
  assert.strictEqual(shown().text, "");

  draftOf("a").value = " /clear";
  const { box, text, offersControl } = shown();
  assert.strictEqual(box?.sends, false);
  expect(text).toContain("Input that begins with / or ! goes to the terminal.");
  assert.ok(offersControl);
});

test("an open dialog is named and blocks nothing", () => {
  const dialog = {
    id: "d",
    kind: "plan",
    openedAt: "2026-01-01T10:00:00.000Z",
  } as const;
  const open = shown({ mirroredItems: [dialog] });
  expect(open.text).toContain("A message would answer it.");
  assert.strictEqual(open.box?.sends, true);

  const ended = { how: "approved", at: dialog.openedAt } as const;
  assert.strictEqual(shown({ mirroredItems: [{ ...dialog, ended }] }).text, "");
});

test("a press of the picture button opens Control", () => {
  const pictures = shown().box?.sender?.pictures;
  assert.ok(pictures && "openElsewhere" in pictures);
  pictures.openElsewhere();
  assert.deepStrictEqual(opened, ["a"]);
});

/* The titles of the controls that the host's being away holds, of these elements. */
const heldOf = (parts: (Node | string)[]) =>
  parts
    .filter((part) => typeof part === "object")
    .map(({ props }) => props as { "aria-disabled"?: string; title?: string })
    .filter((props) => props["aria-disabled"] === "true")
    .map(({ title }) => title);

test("while the host is away only a picture button that adds to its own box is held", () => {
  const { box } = shown();
  const nothing = () => {};
  const intake = {
    paste: nothing,
    dragOver: nothing,
    dragAway: nothing,
    drop: nothing,
    choose: nothing,
    chosen: nothing,
  };
  const pictureButton = (pictures: MessageSender["pictures"]) =>
    partsOf(
      MessageBox({
        ...(box as MessageBoxProps),
        sender: { ...box!.sender!, pictures },
      }),
    ).flatMap((part) =>
      typeof part === "object" && part.type === PictureButton
        ? partsOf((part.type as (props: unknown) => VNode)(part.props))
        : [],
    );
  const { pictures } = box!.sender!;

  BoardStore.offline.value = true;
  assert.deepStrictEqual(heldOf(pictureButton(pictures)), []);
  assert.deepStrictEqual(heldOf(pictureButton(intake)), [NOT_REACHED]);

  BoardStore.offline.value = false;
  assert.deepStrictEqual(heldOf(pictureButton(intake)), []);
});

test("typing takes a delivered message away and no other", () => {
  const message = { text: "Add the loans", id: "m", error: "", answeredAt: 1 };
  sent.value = {
    a: [
      { ...message, key: 2, state: "delivered" },
      { ...message, key: 1, state: "unconfirmed" },
    ],
  };
  shown().box?.sender?.typed();
  assert.deepStrictEqual(
    sent.value.a?.map(({ key }) => key),
    [1],
  );
});

test("a session that takes no messages has no box but keeps the messages sent", () => {
  for (const takesMessages of [false, undefined]) {
    const { box, listsSent } = shown({ takesMessages });
    assert.strictEqual(box, undefined);
    assert.ok(listsSent);
  }
});

/* What the lines of the sent messages say and offer, without the copying. */
function sentLines(fields: Partial<Session>) {
  const list = partsOf(
    SentMessages({ session: { ...SESSION, ...fields } }),
  ).filter((part) => typeof part === "object");
  return list.flatMap(({ type, props }) => {
    if (typeof type !== "function") return [];
    const parts = partsOf((type as (props: unknown) => VNode)(props));
    return [
      {
        said: parts.filter((part) => typeof part === "string"),
        held: heldOf(parts),
        control: parts.some(
          (part) => typeof part === "object" && part.type === OpenControl,
        ),
      },
    ];
  });
}

test("without a box what did not arrive is left with what still works", () => {
  const message = { id: "m", error: "", answeredAt: 1 };
  sent.value = {
    a: [
      { ...message, key: 3, text: "Third", state: "delivered" },
      { ...message, key: 2, text: "Second", state: "unconfirmed" },
      { ...message, key: 1, text: "First", state: "failed" },
    ],
  };
  const offers = (fields: Partial<Session>) =>
    sentLines(fields).map(({ said, control }) => ({
      text: said[0],
      sendAgain: said.includes("Send again"),
      discard: said.includes("Discard"),
      control,
    }));

  expect(offers({})).toHaveLength(3);
  expect(offers({})[1]).toEqual({
    text: "Second",
    sendAgain: true,
    discard: true,
    control: true,
  });
  const left = { sendAgain: false, discard: true, control: false };
  expect(offers({ live: false, takesMessages: undefined })).toEqual([
    { text: "Second", ...left },
    { text: "First", ...left },
  ]);
  expect(offers({ takesMessages: false })).toEqual([
    { text: "Second", ...left, control: true },
    { text: "First", ...left },
  ]);
});

test("while the host is away Send again alone is held of what a message offers", () => {
  const message = { id: "m", error: "", answeredAt: 1, key: 1, text: "First" };
  sent.value = { a: [{ ...message, state: "unconfirmed" }] };
  const held = () => sentLines({}).map(({ held }) => held);

  assert.deepStrictEqual(held(), [[]]);
  BoardStore.offline.value = true;
  assert.deepStrictEqual(held(), [[NOT_REACHED]]);
});

test("no message box has an id, so that several can stand on the page", () => {
  const styles = fs.readdirSync(STYLES).map((file) => path.join(STYLES, file));
  const naming = [...SCRIPTS, ...styles].filter((file) =>
    /#(message-(box|text|send)|image-(add|field))\b|\bid="(message-(box|text|send)|image-(add|field))"/.test(
      fs.readFileSync(file, "utf8"),
    ),
  );
  assert.deepStrictEqual(naming, []);
});
