/* The row of a phase or of a task of the initiative's plan. */

import { createContext } from "preact";
import { useContext, useRef } from "preact/hooks";

import type { StepRow as StepRowModel } from "../rules/initiative-section.ts";
import { stepMark } from "../rules/row-marks.ts";
import type { Progress } from "../views.ts";
import { ListRow } from "./grouped-list.tsx";
import type { NumberBox } from "./grouped-list.tsx";
import { LineParts } from "./line-parts.tsx";
import { useTrackedRow } from "./tracked-row.ts";

/* Where on the page the row stands. */
export type StepPlace = {
  /** The key of the row on the whole page. */
  entryKey: string;
  /** Shows or hides the tasks under the row; is given the pressed button. */
  onFold: (open: boolean, button: Element) => void;
};

export const StepPlaceContext = createContext<StepPlace | null>(null);

export type ShownStep = Omit<StepRowModel, "defaultOpen">;

export function StepRow({
  row,
  onOpen,
}: {
  row: ShownStep;
  onOpen: () => void;
}) {
  const place = useContext(StepPlaceContext);
  if (!place) throw new Error("the row of a step has no place on the page");
  const { entryKey, onFold } = place;
  const ref = useRef<HTMLButtonElement>(null);
  useTrackedRow(ref, entryKey);
  const { id, mark, parts, progress } = row;
  const rowMark = stepMark(mark.kind, mark.forUser);
  const look =
    row.kind === "phase"
      ? { box: { value: id, word: "Phase", tone: boxTone(row) } }
      : { mark: rowMark, number: { value: id, word: "Task" }, nested: true };
  return (
    <ListRow
      {...look}
      rowRef={ref}
      id={entryKey}
      data-step={entryKey}
      tabIndex={-1}
      title={row.title}
      strong={mark.forUser}
      faint={row.done}
      underTitle={progress && <TaskBar {...progress} />}
      lineMark={row.kind === "phase" ? rowMark : undefined}
      line={parts.length > 0 && <LineParts parts={parts} />}
      chevron={!row.foldable}
      unfold={
        row.foldable
          ? {
              id: entryKey + "/fold",
              label: "Tasks of phase " + id,
              open: row.open,
              onToggle: (button) => onFold(!row.open, button),
            }
          : undefined
      }
      onClick={onOpen}
    />
  );
}

/* The bar is for the eye alone: the line says the count in words. */
function TaskBar({ done, total }: Progress) {
  return (
    <span
      class="meter"
      aria-hidden="true"
      style={{ "--share": String(total ? done / total : 0) }}
    />
  );
}

function boxTone({ mark, done }: ShownStep): NumberBox["tone"] {
  if (mark.forUser) return "needs";
  return done ? "outlined" : "plain";
}
