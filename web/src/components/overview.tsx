/* The Overview: the header of the session, then the content of one of its places, or what stands in
   its stead. The items' place has the search field, then the items in groups, among them the notice
   of the session's start and its custom views; the initiative's has that alone. */

import type { ComponentChildren } from "preact";

import { placePanelAttributes } from "../marks.ts";
import { openDeploys } from "../open-session.ts";
import type {
  InitiativeView,
  ItemsPart,
  ListsSnapshot,
} from "../overview-lists.ts";
import { CustomViewGroup } from "./custom-view.tsx";
import { DrawnOnChange } from "./drawn-on-change.ts";
import { ListRow } from "./grouped-list.tsx";
import { InitiativePart } from "./initiative-part.tsx";
import { FinishedItems, ItemGroup, Search } from "./items-frame.tsx";
import { PageStateText } from "./page-states.tsx";
import type { PageState } from "./page-states.tsx";
import type { RowValues } from "./row-values.ts";
import { hasPlaceTabs, SessionHeader } from "./session-header.tsx";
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
  const tabbed = !!overview && hasPlaceTabs(overview.header);
  return (
    <main id="app" hidden={!!overview?.hidden}>
      <div class="main-column" id="main-views">
        <SessionHeader header={overview && overview.header} menu={menu} />
        {overview?.state && <PageStateText state={overview.state} />}
      </div>
      <div
        class="main-column"
        id="main-items"
        {...(tabbed && placePanelAttributes("items"))}
        hidden={place !== "items"}
      >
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
        {...(tabbed && placePanelAttributes("initiative"))}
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
  const { sid, deploys, parts, empty, search, query } = lists;
  return { sid, deploys, parts, empty, search, query };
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
    const { sid, parts, empty, rowValues, timeLabels } = lists;
    return (
      <>
        {lists.search && <Search query={lists.query} />}
        {lists.deploys && (
          <div class="grouped" id="hub-deploys">
            <ul class="grouped-rows" role="list">
              <ListRow title="Deploys" chevron onClick={openDeploys} />
            </ul>
          </div>
        )}
        {empty && <p class="empty items-empty">{empty}</p>}
        {parts.map((part) => (
          <PartOfItems
            key={part.key}
            sid={sid}
            part={part}
            rowValues={rowValues}
            timeLabels={timeLabels}
          />
        ))}
      </>
    );
  }
}

function PartOfItems({
  sid,
  part,
  rowValues,
  timeLabels,
}: Omit<ContentProps, "hidden"> & { part: ItemsPart }) {
  const { pointedAt, unsaved } = rowValues;
  switch (part.kind) {
    case "group":
      return <ItemGroup {...{ sid, part, pointedAt, unsaved, timeLabels }} />;
    case "notice":
      return <WindowNoticeLine sid={sid} notice={part.notice} />;
    case "view":
      return (
        <CustomViewGroup
          sid={sid}
          shown={part.view}
          values={rowValues}
          timeLabels={timeLabels}
        />
      );
    case "finished":
      return (
        <FinishedItems {...{ sid, part, pointedAt, unsaved, timeLabels }} />
      );
  }
}

class InitiativeContent extends PlaceContent<
  ContentProps & { initiative: InitiativeView }
> {
  override render({
    sid,
    initiative,
    rowValues,
    timeLabels,
  }: ContentProps & { initiative: InitiativeView }) {
    return (
      <InitiativePart
        key={initiative.key}
        sid={sid}
        shown={initiative}
        values={rowValues}
        timeLabels={timeLabels}
      />
    );
  }
}
