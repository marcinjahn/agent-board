/* The two buttons of the view switch, which stands in the bar of a phone or in the header. */

import * as Marks from "../marks.ts";
import { pageScript } from "../page-script.ts";
import type { View } from "../rules/page-layout.ts";
import { ViewCount } from "./marks.tsx";

export type ViewSwitch = { sid: string; current: View; waiting: number };

export function ViewButtons({ sid, current, waiting }: ViewSwitch) {
  return (
    <>
      {Marks.VIEW_BUTTONS.map(({ view, label }) => (
        <button
          key={view}
          {...Marks.viewButtonAttributes(view, current)}
          onClick={() => pageScript().openSession(sid, view)}
        >
          {label}
          {view === "decisions" && <ViewCount count={waiting} />}
        </button>
      ))}
    </>
  );
}
