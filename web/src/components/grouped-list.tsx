/* The building stones of a list drawn as groups of plain rows, each group on one surface. They draw
   what they are given and read no store. */

import { toChildArray } from "preact";
import type { ButtonHTMLAttributes, ComponentChildren } from "preact";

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

/* A row that is one target. `line` is cut only where it alone does not fit; `lineRest` and
   `lineEnd` after it stand whole or not at all, `lineRest` going first; each brings its own
   separator. `strong` is for what waits for the user and `faint` for what is over. `tip` is the
   tooltip; the other attributes are those of the button. */
export function ListRow({
  class: name,
  mark,
  title,
  tip,
  strong,
  faint,
  line,
  lineRest,
  lineEnd,
  age,
  figure,
  count,
  chevron,
  ...attributes
}: Omit<ButtonHTMLAttributes, "class" | "title"> & {
  class?: string;
  mark?: ListMark;
  title: string;
  tip?: string;
  strong?: boolean;
  faint?: boolean;
  line?: ComponentChildren;
  lineRest?: ComponentChildren;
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
        <RowText
          name={title}
          line={line}
          lineRest={lineRest}
          lineEnd={lineEnd}
        />
        {age && <span class="grouped-age">{age}</span>}
        {figure && <span class="grouped-figure">{figure}</span>}
        {count}
        {chevron && <Icon name="chevron" />}
      </button>
    </li>
  );
}

/* A row that is not pressed itself; what can be is in its name or its `end`. */
export function PlainRow({
  name,
  tip,
  line,
  end,
}: {
  name: ComponentChildren;
  tip?: string;
  line?: ComponentChildren;
  end?: ComponentChildren;
}) {
  return (
    <li class="grouped-item">
      <div class="grouped-row plain" title={tip}>
        <RowText name={name} line={line} />
        {end}
      </div>
    </li>
  );
}

/* A row that is one switch. While `busy` a press changes nothing; the switch is not `disabled`,
   which would take the focus from it. */
export function SwitchRow({
  label,
  on,
  busy,
  onSwitch,
}: {
  label: string;
  on: boolean;
  busy: boolean;
  onSwitch: (on: boolean) => void;
}) {
  /* A browser that knows the `switch` attribute draws the switch; elsewhere the styles do. */
  const drawn = !("switch" in HTMLInputElement.prototype);
  /* Spread, because the attribute is not among those the types know. */
  const asSwitch = { switch: true };
  return (
    <li class="grouped-item">
      <label class="grouped-row plain">
        <RowText name={label} />
        <input
          type="checkbox"
          class={drawn ? "switch drawn" : "switch"}
          {...asSwitch}
          checked={on}
          aria-disabled={busy}
          onClick={(event) => {
            if (busy) event.preventDefault();
          }}
          onChange={(event) => onSwitch(event.currentTarget.checked)}
        />
      </label>
    </li>
  );
}

/* A row that chooses one of a few values, all of them in sight under its name. `name` is unique on
   the page. */
export function ChoiceRow<Value extends string>({
  name,
  label,
  choices,
  chosen,
  onChoose,
}: {
  name: string;
  label: string;
  choices: readonly { value: Value; words: string }[];
  chosen: Value;
  onChoose: (value: Value) => void;
}) {
  return (
    <li class="grouped-item">
      <fieldset class="choice">
        <legend>{label}</legend>
        <div class="choice-track">
          {choices.map(({ value, words }) => (
            <label key={value}>
              <input
                type="radio"
                name={name}
                value={value}
                checked={value === chosen}
                onChange={() => onChoose(value)}
              />
              <span>{words}</span>
            </label>
          ))}
        </div>
      </fieldset>
    </li>
  );
}

function RowText({
  name,
  line,
  lineRest,
  lineEnd,
}: {
  name: ComponentChildren;
  line?: ComponentChildren;
  lineRest?: ComponentChildren;
  lineEnd?: ComponentChildren;
}) {
  return (
    <span class="grouped-text">
      <span class="grouped-title">{name}</span>{" "}
      {line && (
        <span class="grouped-line">
          <span class="grouped-line-words">{line}</span>
          {(lineRest || lineEnd) && (
            <span class="grouped-line-more">
              {lineRest && (
                <span class="grouped-line-rest">
                  <span>{lineRest}</span>
                </span>
              )}
              {lineEnd && <span class="grouped-line-end">{lineEnd}</span>}
            </span>
          )}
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
