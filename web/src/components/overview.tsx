/* The Overview: the header of the session, its open items, the notice of its start,
   the reports to the user, its custom views and what is finished, or what stands in their place. The
   order is the same whatever waits. */

import { Component } from "preact";
import type { ComponentChildren } from "preact";

import type { ListsSnapshot } from "../overview-lists.ts";
import { CustomViewPart } from "./custom-view.tsx";
import {
  FinishedGroupOf,
  Foot,
  ItemsFrame,
  ReportsPart,
} from "./items-frame.tsx";
import { PageStateText } from "./page-states.tsx";
import type { PageState } from "./page-states.tsx";
import type { RowValues } from "./row-values.ts";
import { SessionHeader } from "./session-header.tsx";
import type { HeaderSnapshot } from "./session-header.tsx";
import { WindowNoticeLine } from "./window-notice.tsx";

export type OverviewSnapshot = {
  /** The Control view stands alone, and without the header. */
  hidden: boolean;
  header: HeaderSnapshot;
  state: PageState | null;
  /** Null while no lists are shown. */
  lists: ListsSnapshot | null;
  /** The lists that the page keeps out of sight while the Control view stands alone. */
  hiddenLists: ListsSnapshot | null;
};

type Props = {
  /** Null until the first redraw. */
  overview: OverviewSnapshot | null;
  /** The session's menu, where the header holds it. */
  menu: ComponentChildren;
  rowValues: RowValues;
  timeLabels: number;
};

export function Overview({ overview, menu, rowValues, timeLabels }: Props) {
  const shown = overview?.lists;
  const lists = shown ?? overview?.hiddenLists;
  return (
    <main id="app" hidden={!!overview?.hidden}>
      <div class="main-column" id="main-views">
        <SessionHeader header={overview && overview.header} menu={menu} />
        {overview?.state && <PageStateText state={overview.state} />}
      </div>
      <div class="main-column" id="main-items" hidden={!shown}>
        {lists && (
          <Lists
            lists={lists}
            hidden={!shown}
            rowValues={rowValues}
            timeLabels={timeLabels}
          />
        )}
      </div>
    </main>
  );
}

type ListsProps = {
  lists: ListsSnapshot;
  hidden: boolean;
  rowValues: RowValues;
  timeLabels: number;
};

/* Out of sight they stay as they were drawn last, and coming back brings them up to date. */
class Lists extends Component<ListsProps> {
  override shouldComponentUpdate(next: ListsProps): boolean {
    return !next.hidden;
  }

  override render({ lists, rowValues, timeLabels }: ListsProps) {
    const { sid, query, reports } = lists;
    const searching = !!query.trim();
    return (
      <>
        <ItemsFrame
          sid={sid}
          items={lists.items}
          search={lists.search}
          query={query}
          values={rowValues}
        />
        {lists.windowNotice && (
          <WindowNoticeLine sid={sid} notice={lists.windowNotice} />
        )}
        {reports && (
          <ReportsPart
            sid={sid}
            reports={reports}
            searching={searching}
            values={rowValues}
            timeLabels={timeLabels}
          />
        )}
        {lists.views.map((shown) => (
          <CustomViewPart
            key={shown.key}
            sid={sid}
            shown={shown}
            values={rowValues}
            timeLabels={timeLabels}
          />
        ))}
        {lists.finished.map((group) => (
          <FinishedGroupOf
            key={group.key}
            sid={sid}
            group={group}
            searching={searching}
            values={rowValues}
            timeLabels={timeLabels}
          />
        ))}
        <Foot sid={sid} confirming={lists.confirmArchive} />
      </>
    );
  }
}
