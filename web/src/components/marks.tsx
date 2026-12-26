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

/* `isMark` and `worded` as for countAttributes(). */
export function Count({
  shown,
  isMark,
  worded,
}: {
  shown: Pick<ShownState, "count" | "label">;
  isMark: boolean;
  worded?: boolean;
}) {
  return <span {...Marks.countAttributes(shown, isMark, worded)}>{shown.count}</span>;
}

/* The count on a button of the view switch; 0 shows none. */
export function ViewCount({ count }: { count: number }) {
  return count ? <span {...Marks.viewCountAttributes(count)}>{count}</span> : null;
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

export function NoticeContent({ tone, children }: { tone: Marks.SignTone; children: ComponentChildren }) {
  return (
    <>
      <SignBeside tone={tone} />
      <span>{children}</span>
    </>
  );
}

/* A box that says what is wrong, marked by the sign of `tone`. */
export function NoticeBox({
  tone,
  children,
  ...attributes
}: Omit<HTMLAttributes<HTMLParagraphElement>, "class"> & { tone: Marks.SignTone }) {
  return (
    <p class={Marks.noticeClass(tone)} {...attributes}>
      <NoticeContent tone={tone}>{children}</NoticeContent>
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
