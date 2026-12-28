/* The building stones of a list drawn as groups of plain rows, each group on one surface. They draw
   what they are given and read no store. */

import { toChildArray } from "preact";
import type { ComponentChildren, HTMLAttributes } from "preact";

import type { DrawingName } from "../drawings.ts";
import { Icon } from "./marks.tsx";

/* Opens and closes a group by its label. */
export type Fold = {
  id: string;
  open: boolean;
  tip?: string;
  onToggle: () => void;
};

/* The drawing at the start of a row, for the eye alone: the words of the row say what it means.
   `square` puts it on a square of its own. */
export type ListMark = {
  drawing: DrawingName;
  tone: "needs" | "accent" | "good" | "idle" | "faint";
  square?: boolean;
};

/* `id` is unique on the page, `number` stands beside the label and `end` at the end of its line.
   `children` are rows; without any there is only the label. */
export function ListGroup({
  id,
  label,
  number,
  end,
  fold,
  children,
}: {
  id: string;
  label: string;
  number?: number;
  end?: ComponentChildren;
  fold?: Fold;
  children?: ComponentChildren;
}) {
  const labelId = id + "-label";
  const words = (
    <>
      <span id={labelId}>{label}</span>{" "}
      {number !== undefined && <span class="grouped-number">{number}</span>}
    </>
  );
  return (
    <div class="grouped" id={id}>
      <div class="grouped-head">
        {fold ? (
          <button
            type="button"
            class="grouped-label"
            id={fold.id}
            title={fold.tip}
            aria-expanded={fold.open ? "true" : "false"}
            onClick={fold.onToggle}
          >
            {words}
            <Icon name="fold" />
          </button>
        ) : (
          <div class="grouped-label">{words}</div>
        )}
        {end && <div class="grouped-head-end">{end}</div>}
      </div>
      {toChildArray(children).length > 0 && (
        <ul class="grouped-rows" role="list" aria-labelledby={labelId}>
          {children}
        </ul>
      )}
    </div>
  );
}

/* A row that is one target. `line` is cut where it is too long and `lineEnd` after it never is.
   `strong` is for what waits for the user and `faint` for what is over. `tip` is the tooltip; the
   other attributes are those of the button. */
export function ListRow({
  class: name,
  mark,
  title,
  tip,
  strong,
  faint,
  line,
  lineEnd,
  age,
  figure,
  count,
  chevron,
  ...attributes
}: Omit<HTMLAttributes<HTMLButtonElement>, "class" | "title"> & {
  class?: string;
  mark?: ListMark;
  title: string;
  tip?: string;
  strong?: boolean;
  faint?: boolean;
  line?: ComponentChildren;
  lineEnd?: ComponentChildren;
  age?: ComponentChildren;
  figure?: ComponentChildren;
  count?: ComponentChildren;
  chevron?: boolean;
}) {
  return (
    <li class={"grouped-item" + indentClass(mark)}>
      <button
        type="button"
        class={
          "grouped-row" +
          (name ? " " + name : "") +
          (strong ? " strong" : "") +
          (faint ? " faint" : "")
        }
        title={tip}
        {...attributes}
      >
        {mark && (
          <span
            class={
              "grouped-mark " + mark.tone + (mark.square ? " on-square" : "")
            }
          >
            <Icon name={mark.drawing} />
          </span>
        )}
        <RowText name={title} line={line} lineEnd={lineEnd} />
        {age && <span class="grouped-age">{age}</span>}
        {figure && <span class="grouped-figure">{figure}</span>}
        {count}
        {chevron && <Icon name="chevron" />}
      </button>
    </li>
  );
}

/* A row that is not pressed itself; what can be is its `end`. */
export function PlainRow({
  name,
  line,
  end,
}: {
  name: ComponentChildren;
  line?: ComponentChildren;
  end?: ComponentChildren;
}) {
  return (
    <li class="grouped-item">
      <div class="grouped-row plain">
        <RowText name={name} line={line} />
        {end}
      </div>
    </li>
  );
}

function RowText({
  name,
  line,
  lineEnd,
}: {
  name: ComponentChildren;
  line?: ComponentChildren;
  lineEnd?: ComponentChildren;
}) {
  return (
    <span class="grouped-text">
      <span class="grouped-title">{name}</span>{" "}
      {line && (
        <span class="grouped-line">
          <span class="grouped-line-words">{line}</span>
          {lineEnd && <span class="grouped-line-end">{lineEnd}</span>}
        </span>
      )}
    </span>
  );
}

/* Says where the text of the row begins, and with it the line above the row. */
function indentClass(mark: ListMark | undefined): string {
  if (!mark) return "";
  return mark.square ? " after-square" : " after-mark";
}
