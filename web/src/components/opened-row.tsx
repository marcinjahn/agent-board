/* The sheet of the one row of the Overview that is open by itself. */

import { createRef } from "preact";

import { focusIfSeen } from "../focus.ts";
import { isStored } from "../overview-lists.ts";
import type { OpenedEntry } from "../overview-lists.ts";
import * as MirroredItems from "../rules/mirrored-items.ts";
import { str } from "../rules/notification-rules.ts";
import { DrawnOnChange } from "./drawn-on-change.ts";
import { Sheet } from "./sheet.tsx";

const WIDTH = 640;

const dialog = createRef<HTMLDialogElement>();
const body = createRef<HTMLDivElement>();

type OpenedRowProps = {
  /** Null while no row is open. */
  entry: OpenedEntry | null;
  onClose: () => void;
  onEscape: () => void;
};

export class OpenedRow extends DrawnOnChange<OpenedRowProps> {
  override render({ entry, onClose, onEscape }: OpenedRowProps) {
    const heading = entry && headingOf(entry);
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
          heading && (
            <>
              <span class="sheet-kind">{heading.kind}</span>
              <span class="sheet-id">{heading.id}</span>
            </>
          )
        }
        onClose={onClose}
        onEscape={onEscape}
      >
        {heading && <h2 class="sheet-title">{heading.title}</h2>}
      </Sheet>
    );
  }
}

type Heading = { kind: string; id: string; title: string };

const ITEM_KINDS: Partial<Record<string, string>> = {
  decision: "Decision",
  action: "Action",
  report: "Report",
  pr: "Pull request",
  waiting: "Waiting",
};

function headingOf(opened: OpenedEntry): Heading {
  if (opened.kind === "step") {
    const { row } = opened.entry;
    return {
      kind: "kind" in row && row.kind === "task" ? "Task" : "Phase",
      id: "id" in row ? str(row.id) : "",
      title: "title" in row ? str(row.title) : "",
    };
  }
  const { entry } = opened;
  if (!isStored(entry))
    return {
      kind: "In the terminal",
      id: "",
      title: MirroredItems.lines(entry.mirrored).title,
    };
  const { id, kind, title } = entry.item;
  return { kind: ITEM_KINDS[str(kind)] ?? "Item", id, title: str(title) };
}

export function isInOpenedRow(element: Element | null): boolean {
  return !!element && !!dialog.current?.contains(element);
}

/* The part with the id `part` if the sheet has it in sight, else what scrolls, so that the keys
   scroll it. */
export function focusOpenedRow(part?: string): void {
  const options = { preventScroll: true };
  const named = part ? document.getElementById(part) : null;
  if (isInOpenedRow(named) && focusIfSeen(named, options)) return;
  body.current?.focus(options);
}
