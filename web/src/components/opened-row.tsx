/* The sheet of the one row of the Overview that is open by itself. */

import { createRef } from "preact";

import { focusIfSeen } from "../focus.ts";
import type { OpenedEntry } from "../overview-lists.ts";
import { RowDrawnOnChange } from "./drawn-on-change.ts";
import {
  ItemContent,
  itemFoot,
  ItemHead,
  itemHeading,
} from "./opened-item.tsx";
import { StepContent, StepHead } from "./opened-step.tsx";
import type { OwnValues } from "./row-values.ts";
import { Sheet } from "./sheet.tsx";

const WIDTH = 640;

const dialog = createRef<HTMLDialogElement>();
const body = createRef<HTMLDivElement>();

type OpenedRowProps = {
  /** The session of the row. */
  sid: string;
  /** Null while no row is open. */
  entry: OpenedEntry | null;
  values: OwnValues;
  /** Another number when the row is to say anew how long ago something was. */
  timeLabels: number;
  onClose: () => void;
  onEscape: () => void;
};

export class OpenedRow extends RowDrawnOnChange<OpenedRowProps> {
  override render({
    sid,
    entry,
    values,
    timeLabels,
    onClose,
    onEscape,
  }: OpenedRowProps) {
    const item = entry?.kind === "item" ? { sid, opened: entry, values } : null;
    const step = entry?.kind === "step" ? entry.step : null;
    const heading = item
      ? itemHeading(item.opened.entry)
      : step && { kind: step.word + " " + step.id, title: step.title };
    return (
      <Sheet
        id="opened-row"
        label={heading ? heading.title || heading.kind : ""}
        open={entry !== null}
        over="pane"
        width={WIDTH}
        dialogRef={dialog}
        bodyRef={body}
        head={
          <>
            {item && <ItemHead {...item} />}
            {step && <StepHead step={step} />}
          </>
        }
        foot={item && itemFoot(item)}
        onClose={onClose}
        onEscape={onEscape}
      >
        {heading && <h2 class="sheet-title">{heading.title}</h2>}
        {/* The key has the field of another item begin with its own draft. */}
        {item && <ItemContent key={item.opened.key} {...item} />}
        {step && (
          <StepContent
            key={entry?.key}
            step={step}
            timeLabels={timeLabels}
            scroller={body}
          />
        )}
      </Sheet>
    );
  }
}

export function isInOpenedRow(element: Element | null): boolean {
  return !!element && !!dialog.current?.contains(element);
}

/* Whether the element is the field for an answer in the sheet, or the button that saves it. */
export function isInAnswerForm(element: Element | null): boolean {
  const form =
    element instanceof HTMLInputElement || element instanceof HTMLButtonElement
      ? element.form
      : null;
  return !!form && isInOpenedRow(form) && form.matches(".answer");
}

/* The part with the id `part` if the sheet has it in sight, else what scrolls, so that the keys
   scroll it. */
export function focusOpenedRow(part?: string): void {
  const options = { preventScroll: true };
  const named = part
    ? dialog.current?.querySelector<HTMLElement>("#" + CSS.escape(part))
    : null;
  if (named && focusIfSeen(named, options)) return;
  body.current?.focus(options);
}

/* Scrolls the sheet, and nothing around it, only as far as the field for an answer needs to stand
   whole in sight. */
export function showAnswerField(): void {
  const field = body.current?.querySelector(".answer .field");
  if (!body.current || !field) return;
  const inner = field.getBoundingClientRect();
  const outer = body.current.getBoundingClientRect();
  const above = Math.floor(inner.top - outer.top);
  const below = Math.ceil(inner.bottom - outer.bottom);
  const top = above < 0 ? above : Math.max(below, 0);
  if (top) body.current.scrollBy({ top, behavior: "instant" });
}
