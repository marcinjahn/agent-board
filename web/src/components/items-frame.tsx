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
import { GroupHeader } from "./group-header.tsx";
import {
  DoneRow,
  MirroredRow,
  PullRequestRow,
  QueueRow,
  WaitingRow,
} from "./item-rows.tsx";
import { ReadReportRow, UnreadReportRow } from "./report-rows.tsx";
import { SectionHeader } from "./section-header.tsx";
import { ViewFrame } from "./view-frame.tsx";

const searchField = createRef<HTMLInputElement>();

export function searchInput(): HTMLInputElement | null {
  return searchField.current;
}

export function ItemsFrame({ lists }: { lists: ListsSnapshot }) {
  const { sid, items, search, query } = lists;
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
        />
      ))}
    </ViewFrame>
  );
}

/* The reports that the user has not read. */
export function ReportsPart({
  lists,
  reports,
}: {
  lists: ListsSnapshot;
  reports: ReportsFrame;
}) {
  const { head, group } = reports;
  return (
    <ViewFrame
      frameKey={REPORTS}
      head={head}
      onFold={changeReportsFold}
      empty={null}
    >
      <ul class="list track reports" aria-labelledby={REPORTS + "/title"}>
        <Rows sid={lists.sid} group={group} searching={!!lists.query.trim()} />
      </ul>
    </ViewFrame>
  );
}

/* What is finished, each group of it a section of its own below the views. */
export function FinishedGroups({ lists }: { lists: ListsSnapshot }) {
  return (
    <>
      {lists.finished.map((group) => (
        <FinishedGroupOf
          key={group.key}
          sid={lists.sid}
          group={group}
          searching={!!lists.query.trim()}
        />
      ))}
    </>
  );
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

type GroupProps = { sid: string; group: ItemGroup; searching: boolean };

function OpenGroupOf(props: GroupProps) {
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

function FinishedGroupOf(props: GroupProps) {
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
  const { sid, group } = props;
  const details = useRef<HTMLDetailsElement>(null);
  /* The browser may open it as well, so the state of a redraw is written once per redraw and not at
     every draw: another draw may come before the `toggle` event that tells of it. */
  useLayoutEffect(() => {
    if (details.current) details.current.open = group.open;
  }, [group]);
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

function Rows({ sid, group, searching }: GroupProps) {
  return (
    <>
      {group.rows.map((entry) => (
        <ItemRow
          key={entry.key}
          sid={sid}
          group={group.key}
          entry={entry}
          searching={searching}
        />
      ))}
    </>
  );
}

function ItemRow({
  group,
  entry,
  ...props
}: {
  sid: string;
  group: GroupKey;
  entry: ItemEntry;
  searching: boolean;
}) {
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
