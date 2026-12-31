/* What the usage strip, the usage line and the view of all usage are made of. In the strip and the
   line all of it is for the eye alone: what a screen reader says of a part stands beside it in a
   `Said`. */

import type { Graph, Point } from "../rules/machine-meters.ts";
import type { AccountView, WindowView } from "../rules/usage-accounts.ts";

/* Ends with a stop, because the parts of a button are read as one name. */
export function Said({ words }: { words: string }) {
  return <span class="visually-hidden">{words}. </span>;
}

/* The box of an account's name, which its row or strip sizes, and in it the words, which are as
   wide as they are for the ground behind them to end where they do. */
export function NameBox({
  account: { label, level },
}: {
  account: AccountView;
}) {
  return (
    <span class="usage-name" aria-hidden="true">
      <span data-level={level ?? undefined}>{label}</span>
    </span>
  );
}

export function AccountName({ account }: { account: AccountView }) {
  const { activity } = account;
  return (
    <>
      <NameBox account={account} />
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
                data-level={window.level ?? undefined}
                style={{ "--share": String(window.share) }}
              />
            )}
          </span>
          <span class="usage-percent">
            <span data-level={window.level ?? undefined}>{window.percent}</span>
          </span>
        </>
      )}
    </>
  );
}

/* The line of a graph that was worked out for `width` and `height`; its box may be another. Empty
   while there is nothing to draw. */
export function GraphLine({
  graph,
  width,
  height,
  filled = false,
}: {
  graph: Graph | null;
  width: number;
  height: number;
  /** With the area under each segment as a shape of its own, so that a hole stays one. */
  filled?: boolean;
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
      {filled &&
        graph?.kind === "drawn" &&
        graph.segments.map((segment, index) => (
          <polygon
            key={`fill-${index}`}
            points={pointList([
              ...segment,
              { x: segment.at(-1)!.x, y: height },
              { x: segment[0]!.x, y: height },
            ])}
          />
        ))}
      {graph?.kind === "drawn" &&
        graph.segments.map((segment, index) => (
          <polyline key={index} points={pointList(segment)} />
        ))}
    </svg>
  );
}

function pointList(points: Point[]): string {
  return points.map(({ x, y }) => `${x},${y}`).join(" ");
}
