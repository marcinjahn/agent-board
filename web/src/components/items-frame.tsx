/* The items of the session as groups of rows, with the search field above them, and the foot of the
   place. A row opens its item by itself. */

import { createRef } from "preact";
import { useLayoutEffect, useRef } from "preact/hooks";

import { archive, askToArchive, keepSession } from "../board-changes.ts";
import { searchBlurred, searchFocused, setQuery } from "../cursor.ts";
import { changeFinishedFold, showWholeSection } from "../folds.ts";
import { rowId } from "../item-place.ts";
import { openRow } from "../opened-row.ts";
import { isStored } from "../overview-lists.ts";
import type { FinishedPart, GroupPart, ItemEntry } from "../overview-lists.ts";
import type { FinishedKey, OpenGroupKey } from "../rules/item-groups.ts";
import * as ItemRules from "../rules/item-rules.ts";
import * as MirroredItems from "../rules/mirrored-items.ts";
import { str } from "../rules/notification-rules.ts";
import type { RowLine } from "../rules/row-lines.ts";
import { itemMark } from "../rules/row-marks.ts";
import { ago } from "../rules/time-ago.ts";
import { sessionOf } from "../sessions.ts";
import * as SelectionStore from "../stores/selection.ts";
import { DrawnOnChange } from "./drawn-on-change.ts";
import { FoldedEnd, ListGroup, ListRow, MoreRow } from "./grouped-list.tsx";
import { refusalOf, Since } from "./row-parts.tsx";
import type { RowValues } from "./row-values.ts";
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
  /** The rows say how long ago something was. */
  timed?: boolean;
};

const GROUPS: Record<OpenGroupKey, GroupLook> = {
  needs: { label: "Needs you", numbered: true, strong: true },
  reports: { label: "To read", numbered: true, strong: true, timed: true },
  prs: { label: "Pull requests, in merge order" },
  waiting: { label: "Waiting on others" },
};

const FINISHED: Record<FinishedKey, GroupLook> = {
  "finished-items": { label: "Finished items", timed: true },
  "finished-prs": { label: "Closed pull requests" },
};

const FINISHED_ID = "items-finished";

type PartProps<Shown> = {
  sid: string;
  part: Shown;
  /** The key of the row a tapped notification was about. */
  pointedAt: string | null;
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
    const { count, open, sections } = part;
    return (
      <FoldedEnd
        id={FINISHED_ID}
        label="Finished"
        number={count}
        fold={{
          id: "finished-toggle",
          open,
          onToggle: (header) => changeFinishedFold(!open, header),
        }}
      >
        {sections.map(({ key, rows, more }) => (
          <ListGroup
            key={key}
            id={"items-" + key}
            label={FINISHED[key].label}
            allOf={sections.length === 1 ? FINISHED_ID : undefined}
          >
            {itemRows({ ...place, look: FINISHED[key], rows, faint: true })}
            {more > 0 && (
              <MoreRow
                words={"Show " + more + " more"}
                onPress={() => showWholeSection(key)}
              />
            )}
          </ListGroup>
        ))}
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
      pointedAt={pointedAt === entry.key}
      refusal={refusalOf(entry, { unsaved: unsaved[entry.key] })}
      timeLabels={look.timed ? timeLabels : undefined}
    />
  ));
}

type ItemRowProps = RowLook & {
  entry: ItemEntry;
  pointedAt: boolean;
  /** Why a change of the item was not saved. It stands in place of the second line. */
  refusal: string | null;
  /** Undefined for a row without an age. */
  timeLabels: number | undefined;
};

/* All that a row is drawn from is among its props, or it would be left as it was. */
class ItemRow extends DrawnOnChange<ItemRowProps> {
  override render(props: ItemRowProps) {
    return <TrackedItemRow {...props} />;
  }
}

function TrackedItemRow({
  sid,
  entry,
  pointedAt,
  refusal,
  timeLabels,
  ...look
}: ItemRowProps) {
  const ref = useRef<HTMLButtonElement>(null);
  useTrackedRow(ref, entry.key);
  const { id, kind, title } = factsOf(entry);
  const at = timeLabels === undefined ? "" : timeOf(entry);
  /* The cursor of the keyboard gives one row of the page a stop of the tab key. */
  return (
    <ListRow
      {...look}
      rowRef={ref}
      id={rowId(id)}
      data-item={id}
      data-session={sid}
      data-landed={pointedAt ? "" : undefined}
      tabIndex={-1}
      mark={itemMark(kind, entry.state)}
      title={title}
      line={
        refusal === null ? (
          lineOf(entry.line)
        ) : (
          <span class="grouped-refusal">{refusal}</span>
        )
      }
      age={ago(at) ? <Since iso={at} /> : null}
      onClick={() =>
        openRow({ sid, kind: "item", key: entry.key }, { by: "press" })
      }
    />
  );
}

function lineOf({ ref, text }: RowLine) {
  if (!ref) return text;
  return (
    <>
      <span class="grouped-ref">{ref}</span> {text}
    </>
  );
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

/* A report is as old as it is, and anything finished as long as it is so. */
function timeOf(entry: ItemEntry): string {
  if (!isStored(entry)) return "";
  const { item, state } = entry;
  return state === "done" || state === "dropped"
    ? str(item.resolvedAt)
    : str(item.createdAt) || str(item.updatedAt);
}

/* Its buttons are for the session it was drawn for: while a redraw is held back another one may be
   selected. */
export function Foot({
  sid,
  confirming,
}: {
  sid: string;
  confirming: boolean;
}) {
  return (
    <ul class="grouped-rows foot" role="list">
      {confirming ? (
        <li key="confirm" class="grouped-item">
          <div class="grouped-row plain">
            <button
              class="btn quiet"
              type="button"
              id="archive-keep"
              onClick={keepSession}
            >
              Keep
            </button>
            <button
              class="btn quiet danger"
              type="button"
              id="archive-confirm"
              onClick={() => {
                if (sessionOf(sid)) archive(sid);
              }}
            >
              Archive this session
            </button>
          </div>
        </li>
      ) : (
        <ListRow
          key="ask"
          class="plain"
          id="archive"
          faint
          title="Archive session"
          onClick={() => askToArchive(sid)}
        />
      )}
    </ul>
  );
}
