/* The Overview: the header of the session, then the content of one of its places, or what stands in
   its stead. The items' place has the open items, the notice of the session's start, the reports to
   the user, its custom views and what is finished, in the same order whatever waits; the
   initiative's has that alone. */

import type { ComponentChildren } from "preact";

import type { CustomView, ListsSnapshot } from "../overview-lists.ts";
import { CustomViewPart } from "./custom-view.tsx";
import { DrawnOnChange } from "./drawn-on-change.ts";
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
  const lists = overview?.lists ?? overview?.hiddenLists;
  const place = overview?.lists?.place;
  const drawn = { rowValues, timeLabels };
  return (
    <main id="app" hidden={!!overview?.hidden}>
      <div class="main-column" id="main-views">
        <SessionHeader header={overview && overview.header} menu={menu} />
        {overview?.state && <PageStateText state={overview.state} />}
      </div>
      <div class="main-column" id="main-items" hidden={place !== "items"}>
        {lists && (
          <ItemsContent
            {...itemsOf(lists)}
            hidden={place !== "items"}
            {...drawn}
          />
        )}
      </div>
      <div
        class="main-column"
        id="main-initiative"
        hidden={place !== "initiative"}
      >
        {lists?.initiative && (
          <InitiativeContent
            sid={lists.sid}
            initiative={lists.initiative}
            hidden={place !== "initiative"}
            {...drawn}
          />
        )}
      </div>
    </main>
  );
}

type ItemsLists = Omit<
  ListsSnapshot,
  "initiative" | "place" | "shownAs" | "opened"
>;

/* What the items' place draws, which a change of anything else leaves alone. */
function itemsOf(lists: ListsSnapshot): ItemsLists {
  const { sid, items, windowNotice, reports, views, finished } = lists;
  const { search, query, confirmArchive } = lists;
  return {
    sid,
    items,
    windowNotice,
    reports,
    views,
    finished,
    search,
    query,
    confirmArchive,
  };
}

type ContentProps = {
  sid: string;
  hidden: boolean;
  rowValues: RowValues;
  timeLabels: number;
};

/* Out of sight a place stays as it was drawn last, and coming back brings it up to date. Only the
   content of another session does not stay, since its rows would keep their ids. */
abstract class PlaceContent<
  Props extends ContentProps,
> extends DrawnOnChange<Props> {
  override shouldComponentUpdate(next: Props): boolean {
    return next.hidden
      ? next.sid !== this.props.sid
      : super.shouldComponentUpdate(next);
  }
}

class ItemsContent extends PlaceContent<ContentProps & ItemsLists> {
  override render(lists: ContentProps & ItemsLists) {
    const { sid, query, reports, rowValues, timeLabels } = lists;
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

class InitiativeContent extends PlaceContent<
  ContentProps & { initiative: CustomView }
> {
  override render({
    sid,
    initiative,
    rowValues,
    timeLabels,
  }: ContentProps & { initiative: CustomView }) {
    return (
      <CustomViewPart
        key={initiative.key}
        sid={sid}
        shown={initiative}
        values={rowValues}
        timeLabels={timeLabels}
      />
    );
  }
}
