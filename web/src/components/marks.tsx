/* The JSX forms of the icons, marks, counts, notices and key hints. */

import type { ComponentChildren, HTMLAttributes } from "preact";

import { ICON_ATTRIBUTES, pathsOf } from "../drawings.ts";
import type { DrawingName } from "../drawings.ts";
import * as Marks from "../marks.ts";
import type { RowMark } from "../rules/row-marks.ts";
import * as BoardStore from "../stores/board.ts";

export function Icon({ name }: { name: DrawingName }) {
  return (
    <svg {...ICON_ATTRIBUTES}>
      {pathsOf(name).map((path) => (
        <path key={path.d} d={path.d} class={path.className} />
      ))}
    </svg>
  );
}

/* The mark of a session, a row or a connection. It is for the eye alone where words beside it say
   what it means; `label` names it where none do. */
export function Mark({
  mark,
  id,
  label,
}: {
  mark: RowMark;
  id?: string;
  label?: string;
}) {
  /* Nothing is known to be at work over the kept board. */
  const working = mark.working && BoardStore.phase.value !== "kept";
  return (
    <span
      id={id}
      class={"grouped-mark " + mark.tone + (mark.square ? " on-square" : "")}
      data-working={working ? "" : undefined}
      role={label ? "img" : undefined}
      title={label}
      aria-label={label}
      aria-hidden={label ? undefined : "true"}
    >
      <Icon key={mark.drawing} name={mark.drawing} />
    </span>
  );
}

/* What a session has besides the mark of its state. */
export const PAUSED_SIGN: RowMark = { drawing: "pause", tone: "idle" };
export const SILENCED_SIGN: RowMark = { drawing: "bell-off", tone: "idle" };

/* Beside the name of a session that does not call for the user. */
export function SilencedBell() {
  return <Mark mark={SILENCED_SIGN} label="silenced" />;
}

/* `alone` as for countAttributes(). */
export function Count({
  counted,
  alone,
}: {
  counted: Marks.Counted;
  alone?: boolean;
}) {
  return (
    <span {...Marks.countAttributes(counted, alone)}>{counted.count}</span>
  );
}

/* The count on a button that leads to a place; 0 shows none. */
export function PlaceCount({ counted }: { counted: Marks.Counted }) {
  if (!counted.count) return null;
  return <span {...Marks.placeCountAttributes(counted)}>{counted.count}</span>;
}

export function SignBeside({ tone }: { tone: Marks.SignTone }) {
  return (
    <span {...Marks.signAttributes(tone)}>
      <Icon name={Marks.troubleDrawing(tone)} />
    </span>
  );
}

export function NoticeContent({
  tone,
  children,
}: {
  tone: Marks.SignTone;
  children: ComponentChildren;
}) {
  return (
    <>
      <SignBeside tone={tone} />
      <span>{children}</span>
    </>
  );
}

/* A box that says what is wrong, marked by the sign of `tone`. `button` is what the user can do about
   it. */
export function NoticeBox({
  tone,
  button,
  children,
  ...attributes
}: Omit<HTMLAttributes<HTMLParagraphElement>, "class"> & {
  tone: Marks.SignTone;
  button?: ComponentChildren;
}) {
  return (
    <p class={Marks.noticeClass(tone)} {...attributes}>
      {button ? (
        <>
          <SignBeside tone={tone} />
          <span class="note-with-button">
            <span>{children}</span>
            {button}
          </span>
        </>
      ) : (
        <NoticeContent tone={tone}>{children}</NoticeContent>
      )}
    </p>
  );
}

/* The space after each key is a text node that takes room beside it. */
export function KeyHint({ keys, label }: { keys: string[]; label: string }) {
  return (
    <span>
      {keys.map((key) => (
        <>
          <kbd>{key}</kbd>{" "}
        </>
      ))}
      {label}
    </span>
  );
}
