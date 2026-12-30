/* The building stones of a list drawn as groups of plain rows, each group on one surface. They draw
   what they are given and read no store. */

import { toChildArray } from "preact";
import type { ButtonHTMLAttributes, ComponentChildren, Ref } from "preact";

import type { RowMark } from "../rules/row-marks.ts";
import { taggedEnding } from "../rules/session-tag.ts";
import type { SessionTag } from "../rules/session-tag.ts";
import { Icon, Mark, PAUSED_SIGN, SilencedBell } from "./marks.tsx";
import { Switch } from "./switch.tsx";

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

/* `id` is unique on the page, `number` stands beside the label, `aside` quietly after it, and `end` at
   the end of its line. `children` are rows; without any there is only the label. A group that is all
   of a `FoldedEnd` has the `id` of that one as `allOf`: its label names the rows, and no second one
   stands below it. */
export function ListGroup({
  id,
  label,
  allOf,
  number,
  aside,
  end,
  fold,
  children,
}: {
  id: string;
  label: string;
  allOf?: string;
  number?: number;
  aside?: string;
  end?: ComponentChildren;
  fold?: Fold;
  children?: ComponentChildren;
}) {
  const labelId = labelIdOf(allOf ?? id);
  return (
    <div class="grouped" id={id}>
      {!allOf && (
        <div class="grouped-head">
          <GroupLabel
            id={labelId}
            label={label}
            number={number}
            aside={aside}
            fold={fold}
          />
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

/* What stands at the end of a list, folded under its label. `number` says how much is in it while it
   is folded. `children` hold its rows, there only while it is open. */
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
  aside,
  fold,
}: {
  id: string;
  label: string;
  number?: number;
  aside?: string;
  fold?: Fold;
}) {
  const counted = (
    <>
      <span id={id}>{label}</span>{" "}
      {number !== undefined && <span class="grouped-number">{number}</span>}
    </>
  );
  /* With an aside the words flow as one text, so that the aside goes to the next line whole. */
  const words = aside ? (
    <span class="grouped-counted">
      {counted} <span class="grouped-aside">{aside}</span>
    </span>
  ) : (
    counted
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

/* A row that is one target, with a second one beside it only where there is an `unfold`, and with
   what stands in `below` under it, which is no part of the target. `box`
   stands in place of the `mark`, `number` quietly in a column of its own before the text.
   `underTitle` is as wide as the text and stands between the title and `line`. `line`
   takes the lines that it needs, `lineMark` stands before it and `lineEnd` at the end of its first
   line. `strong` is for what waits for the user and `faint` for what is over. A `nested` row belongs
   to the one above and, where the window has room, begins where the text of that one does. `tag` is
   drawn as the tag edge, and `paused` and `silenced` as marks after the title. `tip` is the tooltip
   and `rowRef` gets the button; the other attributes are those of the button. */
export function ListRow({
  class: name,
  rowRef,
  mark,
  box,
  number,
  title,
  tip,
  tag,
  paused,
  silenced,
  strong,
  faint,
  nested,
  underTitle,
  lineMark,
  line,
  lineEnd,
  count,
  chevron,
  unfold,
  below,
  ...attributes
}: Omit<ButtonHTMLAttributes, "class" | "title"> & {
  class?: string;
  rowRef?: Ref<HTMLButtonElement>;
  mark?: RowMark;
  box?: NumberBox;
  number?: RowNumber;
  title: string;
  tip?: string;
  tag?: SessionTag | null;
  paused?: boolean;
  silenced?: boolean;
  strong?: boolean;
  faint?: boolean;
  nested?: boolean;
  underTitle?: ComponentChildren;
  lineMark?: RowMark;
  line?: ComponentChildren;
  lineEnd?: ComponentChildren;
  count?: ComponentChildren;
  chevron?: boolean;
  unfold?: Unfold;
  below?: ComponentChildren;
}) {
  const signs = (paused || silenced) && (
    <>
      {paused && <Mark mark={PAUSED_SIGN} label="paused" />}
      {silenced && <SilencedBell />}
    </>
  );
  const text = (
    <RowText
      name={title}
      signs={signs}
      underTitle={underTitle}
      lineMark={lineMark}
      line={line}
      lineEnd={lineEnd}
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
          (faint ? " faint" : "") +
          (tag ? " tag-edge tag-" + tag : "")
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
        {count}
        {chevron && <Icon name="chevron" />}
        {tag && <span class="visually-hidden">{taggedEnding(tag)}</span>}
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
          <Icon name="chevron" />
        </button>
      )}
      {below && <div class="grouped-below">{below}</div>}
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

/* A row that is one switch. */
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
  return (
    <li class="grouped-item">
      <label class="grouped-row plain">
        <RowText name={label} />
        <Switch on={on} busy={busy} onSwitch={onSwitch} />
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

/* `signs` keep their room beside the name, which is cut before them. */
function RowText({
  name,
  signs,
  underTitle,
  lineMark,
  line,
  lineEnd,
}: {
  name: ComponentChildren;
  signs?: ComponentChildren;
  underTitle?: ComponentChildren;
  lineMark?: RowMark;
  line?: ComponentChildren;
  lineEnd?: ComponentChildren;
}) {
  const title = <span class="grouped-title">{name}</span>;
  return (
    <span class="grouped-text">
      {signs ? (
        <span class="grouped-heading">
          {title} <span class="grouped-signs">{signs}</span>
        </span>
      ) : (
        title
      )}{" "}
      {underTitle}
      {line && (
        <span class="grouped-line">
          <span class="grouped-line-words">
            {lineMark && <Mark mark={lineMark} />}
            {line}
          </span>
          {lineEnd && <> {lineEnd}</>}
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
