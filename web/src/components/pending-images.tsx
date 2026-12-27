/* The images that wait to go into the prompt, each with its state. */

import { createRef } from "preact";
import { useLayoutEffect, useState } from "preact/hooks";

import type { DrawingName } from "../drawings.ts";
import { removePendingImage } from "../images.ts";
import {
  isUnconfirmed,
  type PendingImage,
  type PendingState,
} from "../rules/image-attach.ts";
import { keepFocus } from "./keep-focus.ts";
import { Icon } from "./marks.tsx";

const row = createRef<HTMLDivElement>();

export function pendingRow(): HTMLElement {
  if (!row.current) throw new Error("the row of pending images is not on the page");
  return row.current;
}

const MARKS: Record<PendingState, { icon: DrawingName; class: string }> = {
  waiting: { icon: "ring", class: "mark" },
  sending: { icon: "disc", class: "mark ok" },
  failed: { icon: "cross", class: "mark bad" },
};

/* Where the row stands: in the room above the message box, or over the terminal. */
export type PendingRowPlace = { hidden: boolean; over: boolean };

export function PendingImages({
  images,
  place,
  sending,
}: {
  images: PendingImage<File>[];
  place: PendingRowPlace;
  sending: boolean;
}) {
  return (
    <div
      class={place.over ? "pending-images over" : "pending-images"}
      id="pending-images"
      role="list"
      aria-label="Pending images"
      hidden={place.hidden}
      ref={row}
    >
      {images.map((entry, at) => (
        <PendingImageCard key={entry.id} entry={entry} position={at + 1} fixed={sending} />
      ))}
    </div>
  );
}

/* The card's one line has room for few words; `told` is for its title and hidden text. */
function stateWords(entry: PendingImage<File>): { shown: string; told: string } {
  if (entry.state === "failed" && isUnconfirmed(entry.reason)) {
    return { shown: "not confirmed", told: "not confirmed: " + entry.reason };
  }
  const words =
    entry.state === "failed"
      ? "failed: " + entry.reason
      : entry.state === "sending"
        ? "being sent"
        : "waiting";
  return { shown: words, told: words };
}

function PendingImageCard({
  entry,
  position,
  fixed,
}: {
  entry: PendingImage<File>;
  position: number;
  fixed: boolean;
}) {
  const [source] = useState(() => URL.createObjectURL(entry.image));
  useLayoutEffect(() => () => URL.revokeObjectURL(source), [source]);
  const mark = MARKS[entry.state];
  const name = entry.image.name || "Image " + position;
  const state = stateWords(entry);
  const described = `Image ${position}, ${state.told}`;
  return (
    <div class="pending-image" role="listitem" data-id={entry.id} data-state={entry.state}>
      <img src={source} alt="" />
      <span class="pending-text">
        <span class="pending-name" title={name}>
          {name}
        </span>
        <span class="pending-state" aria-hidden="true" title={described}>
          <span class={mark.class}>
            <Icon key={mark.icon} name={mark.icon} />
          </span>
          <span class="pending-state-words">{state.shown}</span>
        </span>
        <span class="visually-hidden">{described}</span>
      </span>
      <button
        type="button"
        class="btn quiet pending-remove"
        aria-label={"Remove image " + position}
        disabled={fixed}
        onPointerDown={keepFocus}
        onClick={() => removePendingImage(entry.id)}
      >
        <Icon name="close" />
      </button>
    </div>
  );
}
