/* The JSX forms of the icons, state marks, counts, notices and key hints. */

import type { ComponentChildren, HTMLAttributes } from "preact";

import { ICON_ATTRIBUTES, pathsOf } from "../drawings.ts";
import type { DrawingName } from "../drawings.ts";
import * as Marks from "../marks.ts";
import type { ShownState, Trouble } from "../rules/session-state.ts";

export function Icon({ name }: { name: DrawingName }) {
  return (
    <svg {...ICON_ATTRIBUTES}>
      {pathsOf(name).map((path) => (
        <path key={path.d} d={path.d} class={path.className} />
      ))}
    </svg>
  );
}

/* Nothing for a state without a mark. `worded` as for markAttributes(). */
export function StateMark({
  shown,
  worded,
}: {
  shown: Pick<ShownState, "shape" | "tone" | "label">;
  worded?: boolean;
}) {
  if (!shown.shape) return null;
  return (
    <i {...Marks.markAttributes(shown, worded)}>
      <Icon name={shown.shape} />
    </i>
  );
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

/* A single number that asks nothing of the user. */
export function NumberBox({ count }: { count: number }) {
  return <span class="number">{count}</span>;
}

/* The count of what waits for the user, with `children` as its words. */
export function NeedsBand({
  counted,
  children,
}: {
  counted: Marks.Counted;
  children: ComponentChildren;
}) {
  return (
    <span class="needs-band">
      {counted.count > 0 && (
        <>
          <Count counted={counted} />{" "}
        </>
      )}
      <span class="needs-words">{children}</span>
    </span>
  );
}

/* The count on a button that leads to a place; 0 shows none. */
export function PlaceCount({ counted }: { counted: Marks.Counted }) {
  if (!counted.count) return null;
  return <span {...Marks.placeCountAttributes(counted)}>{counted.count}</span>;
}

export function TroubleSign({ trouble }: { trouble: Trouble }) {
  return (
    <i {...Marks.troubleAttributes(trouble)}>
      <Icon name={Marks.troubleDrawing(trouble.tone)} />
    </i>
  );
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
