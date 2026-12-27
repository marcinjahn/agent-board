/* The items of the session in their groups, with the search field, and the foot of the view. */

import type { Signal } from "@preact/signals";
import { createRef } from "preact";
import type { ComponentChildren } from "preact";
import { useLayoutEffect, useRef } from "preact/hooks";

import { archive, askToArchive, keepSession } from "../board-changes.ts";
import { searchBlurred, searchFocused, setQuery } from "../cursor.ts";
import { isStored, REPORTS } from "../decisions-lists.ts";
import type {
  GroupKey,
  ItemEntry,
  ItemGroup,
  ListsSnapshot,
  ReportsFrame,
} from "../decisions-lists.ts";
import {
  changeFinishedFold,
  changeItemsFold,
  changeReportsFold,
  rememberFinished,
} from "../folds.ts";
import { sessionOf } from "../sessions.ts";
import * as SelectionStore from "../stores/selection.ts";
import { DrawnOnChange, RowDrawnOnChange } from "./drawn-on-change.ts";
import { GroupHeader } from "./group-header.tsx";
import {
  DoneRow,
  MirroredRow,
  PullRequestRow,
  QueueRow,
  WaitingRow,
} from "./item-rows.tsx";
import type { RowOf } from "./item-rows.tsx";
import { ReadReportRow, UnreadReportRow } from "./report-rows.tsx";
import { ownValues } from "./row-values.ts";
import type { RowValues } from "./row-values.ts";
import { SectionHeader } from "./section-header.tsx";
import { ViewFrame } from "./view-frame.tsx";

const searchField = createRef<HTMLInputElement>();

export function searchInput(): HTMLInputElement | null {
  return searchField.current;
}

type ItemsProps = Pick<ListsSnapshot, "sid" | "items" | "search" | "query"> & {
  values: RowValues;
};

export class ItemsFrame extends DrawnOnChange<ItemsProps> {
  override render({ sid, items, search, query, values }: ItemsProps) {
    return (
      <ViewFrame
        frameKey="items"
        head={items.head}
        onFold={changeItemsFold}
        needsUser
        tools={<Search hidden={!search.shown} query={query} />}
        empty={items.empty}
      >
        {items.groups.map((group) => (
          <OpenGroupOf
            key={group.key}
            sid={sid}
            group={group}
            searching={!!query.trim()}
            values={values}
          />
        ))}
      </ViewFrame>
    );
  }
}

type ReportsProps = {
  sid: string;
  reports: ReportsFrame;
  searching: boolean;
  values: RowValues;
  timeLabels: number;
};

/* The reports that the user has not read. */
export class ReportsPart extends DrawnOnChange<ReportsProps> {
  override render({ reports, ...props }: ReportsProps) {
    const { head, group } = reports;
    return (
      <ViewFrame
        frameKey={REPORTS}
        head={head}
        onFold={changeReportsFold}
        empty={null}
      >
        <ul class="list track reports" aria-labelledby={REPORTS + "/title"}>
          <Rows {...props} group={group} />
        </ul>
      </ViewFrame>
    );
  }
}

/* It stays in the page while it is hidden, so that a key can bring it and give it the focus. */
function Search({ hidden, query }: { hidden: boolean; query: string }) {
  /* A focused field that leaves the page is not sure to be told that it lost the focus. */
  useLayoutEffect(
    () => () => {
      SelectionStore.searchFocused.value = false;
    },
    [],
  );
  return (
    <div class="view-tools" hidden={hidden}>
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
    </div>
  );
}

type GroupProps = {
  sid: string;
  group: ItemGroup;
  searching: boolean;
  values: RowValues;
  /** Of a group whose rows may show how long ago something was. */
  timeLabels?: number;
};

class OpenGroupOf extends DrawnOnChange<GroupProps> {
  override render(props: GroupProps) {
    switch (props.group.key) {
      case "queue":
        return (
          <OpenGroup {...props} id="h-queue" label="Needs you" list="queue" />
        );
      case "prs":
        return (
          <OpenGroup
            {...props}
            id="h-prs"
            label="Pull requests, in merge order"
            list="track"
          />
        );
      case "waiting":
        return (
          <OpenGroup
            {...props}
            id="h-wait"
            label="Waiting on others"
            list="track"
          />
        );
      default:
        return null;
    }
  }
}

/* What is finished, each group of it a section of its own below the views. */
export class FinishedGroupOf extends DrawnOnChange<GroupProps> {
  override render(props: GroupProps) {
    switch (props.group.key) {
      case "prs-finished":
        return (
          <FinishedGroup
            {...props}
            toggleId="finished-prs-toggle"
            label="Closed pull requests"
            kept={SelectionStore.finishedPrsOpen}
          />
        );
      case "done":
        return (
          <FinishedGroup
            {...props}
            toggleId="done-toggle"
            label="Finished items"
            kept={SelectionStore.doneOpen}
          />
        );
      default:
        return null;
    }
  }
}

function OpenGroup({
  id,
  label,
  list,
  ...props
}: GroupProps & { id: string; label: string; list: "queue" | "track" }) {
  const rows = <Rows {...props} />;
  return (
    <section class="group" aria-labelledby={id}>
      <GroupHeader headingId={id} label={label} count={props.group.count} />
      {props.group.key === "waiting" ? (
        <ul class={"list " + list}>{rows}</ul>
      ) : (
        <ol class={"list " + list}>{rows}</ol>
      )}
    </section>
  );
}

/* A section that is closed until the user opens it, which the signal `kept` remembers. A search
   opens it without that being remembered. */
function FinishedGroup({
  toggleId,
  label,
  kept,
  ...props
}: GroupProps & { toggleId: string; label: string; kept: Signal<boolean> }) {
  const { sid, group, searching } = props;
  const details = useRef<HTMLDetailsElement>(null);
  /* The browser may open it as well, so its state is written only where a redraw changed the group and
     not at every draw: another draw may come before the `toggle` event that tells of it. What is
     opened or closed during a search is not remembered, so the end of one writes it again. */
  useLayoutEffect(() => {
    if (details.current) details.current.open = group.open;
  }, [group, searching]);
  function toggled(open: boolean): void {
    if (!SelectionStore.query.value.trim() && SelectionStore.sid.value === sid)
      rememberFinished(kept, open);
  }
  return (
    <details
      ref={details}
      class="view finished"
      onToggle={(event) => toggled(event.currentTarget.open)}
    >
      <summary
        class="view-head"
        id={toggleId}
        onClick={(event) => {
          event.preventDefault();
          if (details.current)
            changeFinishedFold(
              kept,
              !details.current.open,
              event.currentTarget,
            );
        }}
      >
        <h2>
          <SectionHeader
            head={{
              title: label,
              kind: null,
              count: group.count,
              progress: null,
            }}
          />
        </h2>
      </summary>
      <div class="view-body">
        <ul class="list track">
          <Rows {...props} />
        </ul>
      </div>
    </details>
  );
}

/* The groups whose rows show how long ago something was. */
const TIMED: GroupKey[] = ["reports", "done"];

function Rows({ sid, group, searching, values, timeLabels }: GroupProps) {
  const timed = TIMED.includes(group.key);
  return (
    <>
      {group.rows.map((entry) => (
        <ItemRow
          key={entry.key}
          sid={sid}
          group={group.key}
          entry={entry}
          values={ownValues(values, entry.key)}
          searching={searching}
          timeLabels={timed ? timeLabels : undefined}
        />
      ))}
    </>
  );
}

type ItemRowProps = RowOf<ItemEntry> & {
  group: GroupKey;
  timeLabels: number | undefined;
};

/* All that a row is drawn from is among its props, or it would be left as it was. */
class ItemRow extends RowDrawnOnChange<ItemRowProps> {
  override render({ sid, group, entry, values, searching }: ItemRowProps) {
    const props = { sid, values, searching };
    if (!isStored(entry)) return <MirroredRow {...props} entry={entry} />;
    switch (group) {
      case "queue":
        return <QueueRow {...props} entry={entry} />;
      case "prs":
      case "prs-finished":
        return <PullRequestRow {...props} entry={entry} />;
      case "waiting":
        return <WaitingRow {...props} entry={entry} />;
      case "reports":
        return <UnreadReportRow {...props} entry={entry} />;
      case "done":
        return entry.item.kind === "report" ? (
          <ReadReportRow {...props} entry={entry} />
        ) : (
          <DoneRow {...props} entry={entry} />
        );
    }
  }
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
    <div class="foot">
      <div class="acts">
        {confirming ? (
          <>
            <FootButton key="keep" id="archive-keep" onPress={keepSession}>
              Keep
            </FootButton>
            <FootButton
              key="confirm"
              id="archive-confirm"
              danger
              onPress={() => {
                if (sessionOf(sid)) archive(sid);
              }}
            >
              Archive this session
            </FootButton>
          </>
        ) : (
          <FootButton key="ask" id="archive" onPress={() => askToArchive(sid)}>
            Archive session
          </FootButton>
        )}
      </div>
    </div>
  );
}

function FootButton({
  id,
  danger,
  onPress,
  children,
}: {
  id: string;
  danger?: boolean;
  onPress: () => void;
  children: ComponentChildren;
}) {
  return (
    <button
      class={danger ? "btn quiet danger" : "btn quiet"}
      type="button"
      id={id}
      onClick={onPress}
    >
      {children}
    </button>
  );
}
