/* The building stones of a list drawn as groups of plain rows, each group on one surface. They draw
   what they are given and read no store. */

import { toChildArray } from "preact";
import type { ButtonHTMLAttributes, ComponentChildren, Ref } from "preact";

import type { RowMark } from "../rules/row-marks.ts";
import { Icon, Mark } from "./marks.tsx";

/* Opens and closes a group by its label. */
export type Fold = {
  id: string;
  open: boolean;
  tip?: string;
  /** Is given the pressed label. */
  onToggle: (header: HTMLElement) => void;
};

/* The number that something is known by. `word` says what it counts, for assistive technology alone. */
export type RowNumber = {
  value: number | string;
  word?: string;
};

/* A short text in a round box at the start of a row, for what is known by its number. */
export type NumberBox = RowNumber & {
  tone: "needs" | "outlined" | "plain";
};

/* The button at the end of a row that shows and hides what belongs to it. `label` is its name, which
   does not change with its state. */
export type Unfold = {
  id?: string;
  label: string;
  open: boolean;
  /** Is given the pressed button. */
  onToggle: (button: HTMLElement) => void;
};

/* `id` is unique on the page, `number` stands beside the label and `end` at the end of its line.
   `children` are rows; without any there is only the label. A group that is all of a `FoldedEnd` has
   the `id` of that one as `allOf`: its label names the rows, and no second one stands below it. */
export function ListGroup({
  id,
  label,
  allOf,
  number,
  end,
  fold,
  children,
}: {
  id: string;
  label: string;
  allOf?: string;
  number?: number;
  end?: ComponentChildren;
  fold?: Fold;
  children?: ComponentChildren;
}) {
  const labelId = labelIdOf(allOf ?? id);
  return (
    <div class="grouped" id={id}>
      {!allOf && (
        <div class="grouped-head">
          <GroupLabel id={labelId} label={label} number={number} fold={fold} />
          {end && <div class="grouped-head-end">{end}</div>}
        </div>
      )}
      {toChildArray(children).length > 0 && (
        <ul class="grouped-rows" role="list" aria-labelledby={labelId}>
          {children}
        </ul>
      )}
    </div>
  );
}

/* The end of a list, folded under its label. `children` are `ListGroup`s, there only while it is
   open. */
export function FoldedEnd({
  id,
  label,
  number,
  fold,
  children,
}: {
  id: string;
  label: string;
  number: number;
  fold: Fold;
  children?: ComponentChildren;
}) {
  return (
    <div class="folded-end" id={id}>
      <GroupLabel
        id={labelIdOf(id)}
        label={label}
        number={number}
        fold={fold}
      />
      {fold.open && children}
    </div>
  );
}

function labelIdOf(id: string): string {
  return id + "-label";
}

/* The words above a group, `id` being that of the label alone. With a `fold` they are its button. */
export function GroupLabel({
  id,
  label,
  number,
  fold,
}: {
  id: string;
  label: string;
  number?: number;
  fold?: Fold;
}) {
  const words = (
    <>
      <span id={id}>{label}</span>{" "}
      {number !== undefined && <span class="grouped-number">{number}</span>}
    </>
  );
  if (!fold) return <div class="grouped-label">{words}</div>;
  return (
    <button
      type="button"
      class="grouped-label"
      id={fold.id}
      title={fold.tip}
      aria-expanded={fold.open ? "true" : "false"}
      onClick={(event) => fold.onToggle(event.currentTarget)}
    >
      {words}
      <Icon name="fold" />
    </button>
  );
}

/* A row that is one target, with a second one beside it only where there is an `unfold`. `box`
   stands in place of the `mark`, `number` quietly in a column of its own before the text. `line` is
   cut only where it alone does not fit; `lineNext` and `lineLast` follow it in this order, each
   whole or not at all, the last going first; each brings its own separator. In the rows of the
   sessions all of them wrap instead. `lineMark` stands before them. `strong` is for what waits for
   the user and `faint` for what is over. A `nested` row belongs to the one above and begins where the
   text of that one does. `tip` is the tooltip and `rowRef` gets the button; the other attributes are
   those of the button. */
export function ListRow({
  class: name,
  rowRef,
  mark,
  box,
  number,
  title,
  tip,
  strong,
  faint,
  nested,
  lineMark,
  line,
  lineNext,
  lineLast,
  age,
  figure,
  count,
  chevron,
  unfold,
  ...attributes
}: Omit<ButtonHTMLAttributes, "class" | "title"> & {
  class?: string;
  rowRef?: Ref<HTMLButtonElement>;
  mark?: RowMark;
  box?: NumberBox;
  number?: RowNumber;
  title: string;
  tip?: string;
  strong?: boolean;
  faint?: boolean;
  nested?: boolean;
  lineMark?: RowMark;
  line?: ComponentChildren;
  lineNext?: ComponentChildren;
  lineLast?: ComponentChildren;
  age?: ComponentChildren;
  figure?: ComponentChildren;
  count?: ComponentChildren;
  chevron?: boolean;
  unfold?: Unfold;
}) {
  const text = (
    <RowText
      name={title}
      lineMark={lineMark}
      line={line}
      lineNext={lineNext}
      lineLast={lineLast}
    />
  );
  return (
    <li
      class={
        "grouped-item" +
        (box ? " after-box" : indentClass(mark)) +
        (number ? " after-number" : "") +
        (nested ? " nested" : "") +
        (unfold ? " with-unfold" : "")
      }
    >
      <button
        ref={rowRef}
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
        {box ? (
          <span class={"grouped-box " + box.tone}>
            <NumberText number={box} />
          </span>
        ) : (
          mark && <Mark mark={mark} />
        )}{" "}
        {number ? (
          <span class="grouped-numbered">
            <span class="grouped-row-number">
              <NumberText number={number} />
            </span>{" "}
            {text}
          </span>
        ) : (
          text
        )}
        {age && <span class="grouped-age">{age}</span>}
        {figure && <span class="grouped-figure">{figure}</span>}
        {count}
        {chevron && <Icon name="chevron" />}
      </button>
      {unfold && (
        <button
          type="button"
          class="grouped-unfold"
          id={unfold.id}
          aria-label={unfold.label}
          aria-expanded={unfold.open ? "true" : "false"}
          onClick={(event) => unfold.onToggle(event.currentTarget)}
        >
          <Icon name="fold" />
        </button>
      )}
    </li>
  );
}

/* The last row of a cut list, as wide as the list: shows what is left of it. */
export function MoreRow({
  words,
  onPress,
}: {
  words: string;
  onPress: () => void;
}) {
  return (
    <li class="grouped-item">
      <button type="button" class="grouped-row plain more" onClick={onPress}>
        {words}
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

function NumberText({ number: { word, value } }: { number: RowNumber }) {
  return (
    <>
      {word && <span class="visually-hidden">{word + " "}</span>}
      {value}
    </>
  );
}

function RowText({
  name,
  lineMark,
  line,
  lineNext,
  lineLast,
}: {
  name: ComponentChildren;
  lineMark?: RowMark;
  line?: ComponentChildren;
  lineNext?: ComponentChildren;
  lineLast?: ComponentChildren;
}) {
  return (
    <span class="grouped-text">
      <span class="grouped-title">{name}</span>{" "}
      {line && (
        <span class="grouped-line">
          <span class="grouped-line-words">
            {lineMark && <Mark mark={lineMark} />}
            {line}
          </span>
          {lineNext && <span class="grouped-line-next">{lineNext}</span>}
          {lineLast && <span class="grouped-line-last">{lineLast}</span>}
        </span>
      )}
    </span>
  );
}

/* Says where the text of the row begins, and with it the line above the row. */
function indentClass(mark: RowMark | undefined): string {
  if (!mark) return "";
  return mark.square ? " after-square" : " after-mark";
}
