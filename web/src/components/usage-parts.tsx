/* What the usage strip and the usage line are made of. All of it is for the eye alone: what a screen
   reader says of a part stands beside it in a `Said`. */

import type { Graph } from "../rules/machine-meters.ts";
import type { AccountView, WindowView } from "../rules/usage-accounts.ts";

/* Ends with a stop, because the parts of a button are read as one name. */
export function Said({ words }: { words: string }) {
  return <span class="visually-hidden">{words}. </span>;
}

export function AccountName({
  account: { label, activity },
}: {
  account: AccountView;
}) {
  return (
    <>
      <span class="usage-name" aria-hidden="true">
        {label}
      </span>
      {activity?.state === "active" && (
        <span class="usage-active" aria-hidden="true">
          <span class="usage-dot" />
          <span>active</span>
        </span>
      )}
    </>
  );
}

/* The name of a window, its bar and its percentage, each a box of its own for the row or the grid
   that they stand in. */
export function WindowParts({
  name,
  window,
}: {
  name: string;
  window: WindowView;
}) {
  return (
    <>
      <span class="usage-label">{name}</span>
      {window.kind === "ended" ? (
        <span class="usage-ended">{window.words}</span>
      ) : (
        <>
          <span class="usage-bar">
            {window.share !== null && (
              <span
                class="usage-amount"
                style={{ width: window.share * 100 + "%" }}
              />
            )}
          </span>
          <span class="usage-percent">{window.percent}</span>
        </>
      )}
    </>
  );
}

/* The line of a graph that was worked out for `width` and `height`; its box may be narrower. Empty
   while there is nothing to draw. */
export function GraphLine({
  graph,
  width,
  height,
}: {
  graph: Graph | null;
  width: number;
  height: number;
}) {
  return (
    <svg
      class="usage-graph"
      viewBox={`0 0 ${width} ${height}`}
      width={width}
      height={height}
      preserveAspectRatio="none"
      aria-hidden="true"
    >
      {graph?.kind === "drawn" &&
        graph.segments.map((segment, index) => (
          <polyline
            key={index}
            points={segment.map(({ x, y }) => `${x},${y}`).join(" ")}
          />
        ))}
    </svg>
  );
}
