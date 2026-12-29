/* The row of a phase or of a task of the initiative's plan. */

import { createContext } from "preact";
import type { ComponentChild } from "preact";
import { useContext, useRef } from "preact/hooks";

import type {
  Mark,
  StepRow as StepRowModel,
} from "../rules/initiative-section.ts";
import { stepMark } from "../rules/row-marks.ts";
import { sentenceParts } from "../rules/step-sentences.ts";
import { ListRow } from "./grouped-list.tsx";
import type { NumberBox } from "./grouped-list.tsx";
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

/* `time` is the time of the row's age as it is said, null for none. */
export function StepRow({
  row,
  time,
  onOpen,
}: {
  row: ShownStep;
  time: ComponentChild;
  onOpen: () => void;
}) {
  const place = useContext(StepPlaceContext);
  if (!place) throw new Error("the row of a step has no place on the page");
  const { entryKey, onFold } = place;
  const ref = useRef<HTMLButtonElement>(null);
  useTrackedRow(ref, entryKey);
  const { id, mark, age } = row;
  const rowMark = stepMark(mark.kind, mark.forUser);
  const more = row.more && " · " + row.more;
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
      lineMark={row.kind === "phase" ? rowMark : undefined}
      line={mark.text && <CutSentence mark={mark} />}
      {...(row.kind === "phase" ? { lineKept: more } : { lineNext: more })}
      lineLast={row.last && " · " + row.last}
      age={
        age &&
        time && (
          <>
            <span class="visually-hidden">{age.word + " "}</span>
            {time}
          </>
        )
      }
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

function boxTone({ mark, done }: ShownStep): NumberBox["tone"] {
  if (mark.forUser) return "needs";
  return done ? "outlined" : "plain";
}

/* On one line the sentence is cut in its middle, so that the state and the minutes stay in sight. In
   a narrow list it takes two lines and is cut at its end. */
function CutSentence({ mark }: { mark: Mark }) {
  const { start, middle, end } = sentenceParts(mark.text);
  return (
    <span class={mark.kind === "warn" ? "cut-sentence warn" : "cut-sentence"}>
      {start && <span class="cut-kept">{start}</span>}
      <span class="cut-middle">{middle}</span>
      {end && <span class="cut-kept">{end}</span>}
    </span>
  );
}
