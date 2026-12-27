/* The Decisions view: the header of the session, its open items, the notice of its start,
   the reports to the user, its custom views and what is finished, or what stands in their place. The
   order is the same whatever waits. */

import { useLayoutEffect } from "preact/hooks";

import type { ListsSnapshot } from "../decisions-lists.ts";
import { settlePlace } from "../place.ts";
import type { Place } from "../place.ts";
import { CustomViewPart } from "./custom-view.tsx";
import { FinishedGroups, Foot, ItemsFrame, ReportsPart } from "./items-frame.tsx";
import { PageStateText } from "./page-states.tsx";
import type { PageState } from "./page-states.tsx";
import { RowValuesProvider } from "./row-values.ts";
import type { RowValues } from "./row-values.ts";
import { SessionHeader } from "./session-header.tsx";
import type { HeaderSnapshot } from "./session-header.tsx";
import { WindowNoticeLine } from "./window-notice.tsx";

export type DecisionsSnapshot = {
  /** The Control view stands alone, and without the header. */
  hidden: boolean;
  header: HeaderSnapshot;
  state: PageState | null;
  /** Null while no lists are shown. */
  lists: ListsSnapshot | null;
};

type Props = {
  /** Null until the first redraw. */
  decisions: DecisionsSnapshot | null;
  rowValues: RowValues;
  /** What the page showed before the change that this draw completes, if it is one. */
  place: Place | null;
};

export function DecisionsView({ decisions, rowValues, place }: Props) {
  /* The only place where the scroll is corrected. By then all heights are those of this draw, the
     note's included, and each `place` is settled once. */
  useLayoutEffect(() => {
    if (place) settlePlace(place);
  }, [place]);
  const lists = decisions && decisions.lists;
  return (
    <main id="app" hidden={!!decisions?.hidden}>
      <RowValuesProvider value={rowValues}>
        <div class="main-column" id="main-views">
          <SessionHeader header={decisions && decisions.header} />
          {decisions?.state && <PageStateText state={decisions.state} />}
        </div>
        <div class="main-column" id="main-items" hidden={!lists}>
          {lists && (
            <>
              <ItemsFrame lists={lists} />
              {lists.windowNotice && (
                <WindowNoticeLine sid={lists.sid} notice={lists.windowNotice} />
              )}
              {lists.reports && <ReportsPart lists={lists} reports={lists.reports} />}
              {lists.views.map((shown) => (
                <CustomViewPart key={shown.key} sid={lists.sid} shown={shown} />
              ))}
              <FinishedGroups lists={lists} />
              <Foot sid={lists.sid} confirming={lists.confirmArchive} />
            </>
          )}
        </div>
      </RowValuesProvider>
    </main>
  );
}
