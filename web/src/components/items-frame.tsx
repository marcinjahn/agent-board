/* The items of the session as groups of rows, with the search field above them. A row opens its item
   by itself. */

import { createRef } from "preact";
import { useLayoutEffect, useRef } from "preact/hooks";

import { searchBlurred, searchFocused, setQuery } from "../cursor.ts";
import { changeFinishedFold, showWholeSection } from "../folds.ts";
import { rowId } from "../item-place.ts";
import { openRow } from "../opened-row.ts";
import { isStored } from "../overview-lists.ts";
import type { FinishedPart, GroupPart, ItemEntry } from "../overview-lists.ts";
import type { FinishedKey, OpenGroupKey } from "../rules/item-groups.ts";
import * as ItemRules from "../rules/item-rules.ts";
import { saysTime } from "../rules/line-parts.ts";
import * as MirroredItems from "../rules/mirrored-items.ts";
import { str } from "../rules/notification-rules.ts";
import type { RowLine } from "../rules/row-lines.ts";
import { itemMark } from "../rules/row-marks.ts";
import * as SelectionStore from "../stores/selection.ts";
import { DrawnOnChange } from "./drawn-on-change.ts";
import { FoldedEnd, ListGroup, ListRow, MoreRow } from "./grouped-list.tsx";
import { LineParts } from "./line-parts.tsx";
import { refusalOf } from "./row-parts.tsx";
import {
  pointedAttributes,
  pointedOf,
  type Pointed,
  type RowValues,
} from "./row-values.ts";
import { useTrackedRow } from "./tracked-row.ts";

const searchField = createRef<HTMLInputElement>();

export function searchInput(): HTMLInputElement | null {
  return searchField.current;
}

export function Search({ query }: { query: string }) {
  /* A focused field that leaves the page is not sure to be told that it lost the focus. */
  useLayoutEffect(
    () => () => {
      SelectionStore.searchFocused.value = false;
    },
    [],
  );
  return (
    <div class="search">
      <input
        ref={searchField}
        type="search"
        class="field"
        id="q"
        placeholder="Search items"
        aria-label="Search items"
        autocomplete="off"
        spellcheck={false}
        value={query}
        onInput={(event) => setQuery(event.currentTarget.value)}
        onFocus={searchFocused}
        onBlur={(event) => searchBlurred(event.currentTarget)}
      />
      <kbd aria-hidden="true">/</kbd>
    </div>
  );
}

type GroupLook = {
  label: string;
  /** The label says how many rows there are. */
  numbered?: boolean;
  strong?: boolean;
};

const GROUPS: Record<OpenGroupKey, GroupLook> = {
  needs: { label: "Needs you", numbered: true, strong: true },
  reports: { label: "To read", numbered: true, strong: true },
  prs: { label: "Pull requests, in merge order" },
  waiting: { label: "Waiting on others" },
};

const FINISHED: Record<FinishedKey, GroupLook> = {
  "read-reports": { label: "Read reports" },
  "finished-items": { label: "Finished items" },
  "finished-prs": { label: "Closed pull requests" },
};

type PartProps<Shown> = {
  sid: string;
  part: Shown;
  /** The row a tapped notification was about. */
  pointedAt: RowValues["pointedAt"];
  unsaved: RowValues["unsaved"];
  timeLabels: number;
};

export class ItemGroup extends DrawnOnChange<PartProps<GroupPart>> {
  override render({ part, ...place }: PartProps<GroupPart>) {
    const look = GROUPS[part.key];
    return (
      <ListGroup
        id={"items-" + part.key}
        label={look.label}
        number={look.numbered ? part.rows.length : undefined}
      >
        {itemRows({ ...place, look, rows: part.rows, chevron: true })}
      </ListGroup>
    );
  }
}

export class FinishedItems extends DrawnOnChange<PartProps<FinishedPart>> {
  override render({ part, ...place }: PartProps<FinishedPart>) {
    const { key, count, open, rows, more } = part;
    const look = FINISHED[key];
    const id = "items-" + key;
    return (
      <FoldedEnd
        id={id}
        label={look.label}
        number={count}
        fold={{
          id: key + "-toggle",
          open,
          onToggle: (header) => changeFinishedFold(key, !open, header),
        }}
      >
        <ListGroup id={key + "-rows"} label={look.label} allOf={id}>
          {itemRows({ ...place, look, rows, faint: true })}
          {more > 0 && (
            <MoreRow
              words={"Show " + more + " more"}
              onPress={() => showWholeSection(key)}
            />
          )}
        </ListGroup>
      </FoldedEnd>
    );
  }
}

type RowLook = {
  sid: string;
  strong?: boolean;
  faint?: boolean;
  chevron?: boolean;
};

function itemRows({
  look,
  rows,
  pointedAt,
  unsaved,
  timeLabels,
  ...shared
}: RowLook &
  Omit<PartProps<unknown>, "part"> & { look: GroupLook; rows: ItemEntry[] }) {
  return rows.map((entry) => (
    <ItemRow
      key={entry.key}
      {...shared}
      entry={entry}
      strong={look.strong}
      pointedAt={pointedOf(pointedAt, entry.key)}
      refusal={refusalOf(entry, { unsaved: unsaved[entry.key] })}
      timeLabels={saysTime(entry.line.parts) ? timeLabels : undefined}
    />
  ));
}

type ItemRowProps = RowLook & {
  entry: ItemEntry;
  pointedAt: Pointed | undefined;
  /** Why a change of the item was not saved. It stands in place of the second line. */
  refusal: string | null;
  /** Has the row drawn again once its time needs other words; undefined for a row without one. */
  timeLabels: number | undefined;
};

/* All that a row is drawn from is among its props, or it would be left as it was. */
class ItemRow extends DrawnOnChange<ItemRowProps> {
  override render({ timeLabels: _, ...props }: ItemRowProps) {
    return <TrackedItemRow {...props} />;
  }
}

function TrackedItemRow({
  sid,
  entry,
  pointedAt,
  refusal,
  ...look
}: Omit<ItemRowProps, "timeLabels">) {
  const ref = useRef<HTMLButtonElement>(null);
  useTrackedRow(ref, entry.key);
  const { id, kind, title } = factsOf(entry);
  /* The cursor of the keyboard gives one row of the page a stop of the tab key. */
  return (
    <ListRow
      {...look}
      rowRef={ref}
      id={rowId(id)}
      data-item={id}
      data-session={sid}
      {...pointedAttributes(pointedAt)}
      tabIndex={-1}
      mark={itemMark(kind, entry.state)}
      title={title}
      line={
        refusal === null ? (
          <ItemLine line={entry.line} />
        ) : (
          <span class="grouped-refusal">{refusal}</span>
        )
      }
      onClick={() =>
        openRow({ sid, kind: "item", key: entry.key }, { by: "press" })
      }
    />
  );
}

function ItemLine({ line: { ref, parts } }: { line: RowLine }) {
  const named = { text: ref, drawn: <span class="grouped-ref">{ref}</span> };
  return <LineParts parts={ref ? [named, ...parts] : parts} />;
}

function factsOf(entry: ItemEntry): {
  id: string;
  kind: string;
  title: string;
} {
  if (!isStored(entry)) {
    const { mirrored } = entry;
    return {
      id: mirrored.id,
      kind: "dialog",
      title: MirroredItems.summary(mirrored),
    };
  }
  const { item } = entry;
  const kind = str(item.kind);
  const title = str(item.title);
  return {
    id: item.id,
    kind,
    title: title || (kind === "pr" ? ItemRules.pullRef(item) : ""),
  };
}
