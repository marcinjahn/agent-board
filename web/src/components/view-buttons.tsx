/* The two buttons of the view switch, which stands in the bar of a phone or in the header. */

import * as Marks from "../marks.ts";
import { openSession } from "../open-session.ts";
import type { View } from "../rules/page-layout.ts";
import { ViewCount } from "./marks.tsx";

export type ViewSwitch = { sid: string; current: View; waiting: Marks.Counted };

export function ViewButtons({ sid, current, waiting }: ViewSwitch) {
  return (
    <>
      {Marks.VIEW_BUTTONS.map(({ view, label }) => (
        <button
          key={view}
          {...Marks.viewButtonAttributes(view, current)}
          onClick={() => openSession(sid, view)}
        >
          {label}
          {view === "decisions" && <ViewCount counted={waiting} />}
        </button>
      ))}
    </>
  );
}
