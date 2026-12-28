/* A custom view, and all that its module may draw with. */

import { Fragment } from "preact";
import type { VNode } from "preact";
import { useRef } from "preact/hooks";

import type { CustomView, ViewEntry } from "../overview-lists.ts";
import { changeFold } from "../folds.ts";
import { rowId } from "../item-place.ts";
import type { Item } from "../payloads.ts";
import { ago } from "../rules/time-ago.ts";
import type { Child, ViewModule, ViewTools } from "../views.ts";
import { DrawnOnChange, RowDrawnOnChange } from "./drawn-on-change.ts";
import { GroupHeader } from "./group-header.tsx";
import { Icon, SignBeside } from "./marks.tsx";
import { ModuleElement } from "./module-element.tsx";
import {
  CommandBlocks,
  DeliveryHint,
  IdButton,
  OutsideLink,
  PullRequestChips,
  RefusalLine,
  Row,
  SendAgainButton,
  Since,
  refusalOf,
} from "./row-parts.tsx";
import { ownValues } from "./row-values.ts";
import type { OwnValues, RowValues } from "./row-values.ts";
import { useTrackedRow } from "./tracked-row.ts";
import { ViewFrame, ViewGroup, titleIdOf } from "./view-frame.tsx";

type ViewProps = {
  sid: string;
  shown: CustomView;
  values: RowValues;
  timeLabels: number;
};

/* The view in a frame of its own. */
export class CustomViewPart extends DrawnOnChange<ViewProps> {
  override render(props: ViewProps) {
    return (
      <ViewFrame {...frameOf(props)}>
        <ViewRows {...props} class="track" />
      </ViewFrame>
    );
  }
}

/* The view as one of the groups of the items. */
export class CustomViewGroup extends DrawnOnChange<ViewProps> {
  override render(props: ViewProps) {
    return (
      <ViewGroup {...frameOf(props)}>
        <ViewRows {...props} class="grouped-rows" />
      </ViewGroup>
    );
  }
}

function frameOf({ sid, shown }: ViewProps) {
  const { key, view, head, headKey, empty } = shown;
  return {
    frameKey: key,
    view: view.name,
    head,
    onFold: (open: boolean, header: Element) =>
      changeFold(sid, view, headKey, open, header),
    empty,
  };
}

function ViewRows({
  class: name,
  sid,
  shown,
  values,
  timeLabels,
}: ViewProps & { class: string }) {
  const { key, view, rows, items } = shown;
  if (!rows.length) return null;
  return (
    <ul class={"list " + name} role="list" aria-labelledby={titleIdOf(key)}>
      {rows.map((entry) => (
        <DrawnRow
          key={elementKey(entry)}
          sid={sid}
          view={view}
          entry={entry}
          items={items}
          values={ownValues(values, entry.key)}
          timeLabels={timeLabels}
        />
      ))}
    </ul>
  );
}

/* An item's row is replaced when its mark changes. Any other keeps its element, and with it the
   focus and a press that has begun on its button; only what stands inside is built anew. */
function elementKey({ key, mark, row }: ViewEntry): string {
  return row.itemId === undefined ? key : JSON.stringify([key, mark]);
}

type RowPlace = {
  sid: string;
  view: ViewModule;
  entry: ViewEntry;
  /** The items of the session, any of which the module may draw. */
  items: Item[];
  values: OwnValues;
};

type DrawnRowProps = RowPlace & { timeLabels: number };

/* `draw` runs also where only the time labels are said anew, as only the module knows whether it
   shows a time. */
class DrawnRow extends RowDrawnOnChange<DrawnRowProps> {
  /* The mark says nothing of an item that the module draws in the row of something else. */
  drewOther = false;

  override shouldComponentUpdate(next: DrawnRowProps): boolean {
    return super.shouldComponentUpdate(
      this.drewOther ? next : { ...next, items: this.props.items },
    );
  }

  override render(place: DrawnRowProps) {
    this.drewOther = false;
    const tools = viewTools(place, () => {
      this.drewOther = true;
    });
    return <>{place.view.draw(place.entry.row, tools)}</>;
  }
}

/* The character that marks a warning in a chip of a view. */
const WARN_CHARACTER = "!";

/* All that a view module may draw with, for the one row at `place`. `onOther` is told of an item that
   is not the one of the row. */
function viewTools(place: RowPlace, onOther: () => void): ViewTools {
  const { sid, entry, items, values } = place;
  const id =
    entry.row.itemId === undefined ? entry.key : rowId(entry.row.itemId);
  let links = 0;
  return {
    element: (tag, props, ...children) => (
      <ModuleElement tag={tag} props={props}>
        {children}
      </ModuleElement>
    ),
    /* The text alone where `url` is no web address. The id keeps the focus on the link when the row
       is drawn anew. */
    link(url, text) {
      links += 1;
      return url !== null && /^https?:\/\//.test(url) ? (
        <OutsideLink href={url} label={text} id={id + "/link/" + links} />
      ) : (
        text
      );
    },
    /* `sign` is for the eye alone. */
    chip: (tone, text, sign) => (
      <span class={tone ? "chip " + tone : "chip"}>
        {sign && <ChipSign character={sign} />}
        {sign ? " " + text : text}
      </span>
    ),
    time: (iso) => (ago(iso) ? <Since iso={iso} /> : null),
    pullRequestChips: (prState, checks, finished) => (
      <PullRequestChips prState={prState} checks={checks} finished={finished} />
    ),
    row: (options, name, facts) => (
      <FoldableRow
        place={place}
        id={id}
        options={options}
        name={name}
        facts={facts}
      />
    ),
    group: (options, label, count) => (
      <GroupRow
        place={place}
        id={id}
        options={options}
        label={label}
        count={count}
      />
    ),
    itemRow: (itemId, options, body) => {
      const own = entry.item?.id === itemId;
      if (!own) onOther();
      const item = own
        ? entry.item
        : items.find((other) => other.id === itemId);
      if (!item) throw new Error("the session has no item " + itemId);
      return (
        <ViewItemRow
          sid={sid}
          entry={entry}
          values={values}
          item={item}
          options={options}
          body={body}
        />
      );
    },
  };
}

/* What stands for the mark `character` of a chip: the warn sign for a warning, as everywhere on the
   page, else the character itself. */
function ChipSign({ character }: { character: string }) {
  return character === WARN_CHARACTER ? (
    <SignBeside tone="warn" />
  ) : (
    <span aria-hidden="true">{character}</span>
  );
}

/* A row that is no item: its name, which is the button that folds what is below it where it is
   `foldable`, and the facts under the name. A `nested` row belongs to the one above it. */
function FoldableRow({
  place,
  id,
  options,
  name,
  facts,
}: {
  place: RowPlace;
  id: string;
  options: Parameters<ViewTools["row"]>[0];
  name: Child;
  facts: Child | undefined;
}) {
  const open = !!options.open;
  const ref = useRef<HTMLLIElement>(null);
  useTrackedRow(ref, place.entry.key);
  return (
    <li ref={ref} id={id} class={options.nested ? "nested" : undefined}>
      {options.foldable ? (
        <button
          class="fold"
          type="button"
          id={id + "/fold"}
          aria-expanded={open}
          onClick={({ currentTarget }) =>
            changeFold(
              place.sid,
              place.view,
              place.entry.row.key,
              !open,
              currentTarget,
            )
          }
        >
          <Fragment key={place.entry.mark}>{name}</Fragment>
          <Icon name="fold" />
        </button>
      ) : (
        <div class="fold">
          <Fragment key={place.entry.mark}>{name}</Fragment>
        </div>
      )}
      <div class="row" hidden={isNothing(facts)}>
        <Fragment key={place.entry.mark}>{facts}</Fragment>
      </div>
    </li>
  );
}

/* A row that heads the rows after it and folds them. Those after a `past` one are history. */
function GroupRow({
  place,
  id,
  options,
  label,
  count,
}: {
  place: RowPlace;
  id: string;
  options: Parameters<ViewTools["group"]>[0];
  label: string;
  count: number;
}) {
  const ref = useRef<HTMLLIElement>(null);
  useTrackedRow(ref, place.entry.key);
  return (
    <li ref={ref} id={id} class={options.past ? "group-row past" : "group-row"}>
      <GroupHeader
        label={label}
        count={count}
        fold={{
          id: id + "/fold",
          open: options.open,
          onToggle: (header) =>
            changeFold(
              place.sid,
              place.view,
              place.entry.row.key,
              !options.open,
              header,
            ),
        }}
      />
    </li>
  );
}

function isNothing(child: Child | false | undefined): boolean {
  return Array.isArray(child)
    ? child.every(isNothing)
    : child == null || child === false;
}

/* The row of an item: what the module draws of it, and the controls that every item has. The number
   is that of the model's row where this has an item, as the keyboard cursor reads it there. */
function ViewItemRow({
  sid,
  entry,
  values,
  item,
  options,
  body,
}: {
  sid: string;
  entry: ViewEntry;
  values: OwnValues;
  item: Item;
  options: Parameters<ViewTools["itemRow"]>[1];
  body: Child;
}): VNode {
  const of = { sid, id: item.id, shownIn: entry.key };
  const { delivery } = options;
  const refusal = refusalOf(entry, values);
  return (
    <Row
      of={of}
      values={values}
      number={entry.item ? entry.row.number : options.number}
      class={options.gone ? "gone" : undefined}
    >
      <div class="body">
        {/* The element of a row that is no item of the model stays when its mark changes. */}
        <Fragment key={entry.mark}>
          {body}
          <CommandBlocks of={of} item={item} copied={values.copied} />
          {delivery && (
            <div class="row">
              <DeliveryHint delivery={delivery} />
              {delivery.sendAgain && <SendAgainButton of={of} />}
              <RefusalLine beside text={refusal.beside} />
            </div>
          )}
          <IdButton of={of} item={item} copied={values.copied} />
        </Fragment>
      </div>
    </Row>
  );
}
