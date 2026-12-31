/* The block "Timeline" of a task's sheet: what its agents did, line by line, in a box that scrolls by
   itself. Like the block "Activity" it follows its store by itself. */

import { Component, createRef } from "preact";
import type { ComponentChildren } from "preact";
import { useState } from "preact/hooks";

import { timelineNow } from "../kept-clock.ts";
import {
  lacksEarlier,
  takeOverRows,
  timelineHead,
  timelineRows,
  withEarlier,
} from "../rules/task-timeline.ts";
import type { TimelineRow } from "../rules/task-timeline.ts";
import { askEarlier } from "../step-work.ts";
import * as StepWorkStore from "../stores/step-work.ts";
import { DrawnOnChange } from "./drawn-on-change.ts";
import { Icon, Mark } from "./marks.tsx";
import { markUnfolding } from "./unfolding.ts";

/* What the box showed before a change of its lines. */
type Place = {
  isAtFoot: boolean;
  /** The lines in sight, each with how far it was below the top of the box. */
  inSight: { line: Element; top: number }[];
  /** Whether the button for earlier lines had the focus. */
  isOnButton: boolean;
};

/* `timeLabels` is another number when the lines are to say anew how long something runs. */
export class StepTimeline extends Component<{ timeLabels: number }> {
  private rows: TimelineRow[] = [];
  private readonly box = createRef<HTMLDivElement>();
  private readonly list = createRef<HTMLOListElement>();
  private readonly button = createRef<HTMLButtonElement>();

  override componentDidMount(): void {
    this.keepPlace(null);
  }

  override getSnapshotBeforeUpdate(): Place | null {
    const box = this.box.current;
    const list = this.list.current;
    if (!box || !list) return null;
    const { top, bottom } = box.getBoundingClientRect();
    return {
      /* Heights are whole numbers here, and the place scrolled to is not. */
      isAtFoot: box.scrollHeight - box.scrollTop - box.clientHeight < 2,
      inSight: Array.from(list.children, (line) => ({
        line,
        rect: line.getBoundingClientRect(),
      }))
        .filter(({ rect }) => rect.bottom > top && rect.top < bottom)
        .map(({ line, rect }) => ({ line, top: rect.top - top })),
      isOnButton:
        !!this.button.current && document.activeElement === this.button.current,
    };
  }

  override componentDidUpdate(
    _props: unknown,
    _state: unknown,
    place: Place | null,
  ): void {
    this.keepPlace(place);
  }

  /* Null for a box that is new. Only the box is scrolled, never what is around it. */
  private keepPlace(place: Place | null): void {
    const box = this.box.current;
    if (!box) return;
    if (!place || place.isAtFoot) {
      box.scrollTop = box.scrollHeight;
    } else {
      const kept = place.inSight.find(({ line }) => line.isConnected);
      if (kept) {
        const { top } = box.getBoundingClientRect();
        const moved = kept.line.getBoundingClientRect().top - top - kept.top;
        if (moved) box.scrollTop += moved;
      }
    }
    if (place?.isOnButton && !this.button.current)
      box.focus({ preventScroll: true });
  }

  override render() {
    const work = StepWorkStore.work.value;
    if (work?.timeline.state !== "told") return null;
    const timeline = withEarlier(work.timeline.answer, work.earlierPages);
    if (!timeline.lines.length) return null;
    const now = timelineNow();
    this.rows = takeOverRows(this.rows, timelineRows(timeline, now));
    return (
      <section class="step-work">
        <h3>
          Timeline{" "}
          <span class="timeline-head">{timelineHead(timeline, now)}</span>
        </h3>
        <div
          ref={this.box}
          class="timeline-box"
          role="region"
          aria-label="Timeline"
          tabIndex={0}
          data-scrolls=""
        >
          {timeline.earlier !== null && (
            <div class="timeline-earlier">
              <button
                ref={this.button}
                type="button"
                class="btn quiet small"
                aria-disabled={
                  work.earlierWish === "asked" ? "true" : undefined
                }
                onClick={askEarlier}
              >
                Earlier
              </button>
              {work.earlierWish === "failed" && (
                <span role="status">The host did not send them.</span>
              )}
            </div>
          )}
          {lacksEarlier(timeline) && (
            <p class="timeline-lacks">earlier entries not kept</p>
          )}
          <ol ref={this.list} class="timeline-lines">
            {this.rows.map((row) => (
              <Line key={row.key} row={row} />
            ))}
          </ol>
        </div>
      </section>
    );
  }
}

class Line extends DrawnOnChange<{ row: TimelineRow }> {
  override render({ row }: { row: TimelineRow }) {
    const { command, file, text } = row;
    return (
      <li class="timeline-line" data-depth={row.depth || undefined}>
        <time class="timeline-clock" dateTime={row.at}>
          {row.clock}
        </time>
        <div class="timeline-said">
          {command || file ? (
            <Unfolding row={row}>
              <Details row={row} />
            </Unfolding>
          ) : (
            <>
              <span>{text}</span>
              <Details row={row} />
            </>
          )}
        </div>
      </li>
    );
  }
}

function Details({ row }: { row: TimelineRow }) {
  return (
    <>
      {row.count && <span class="timeline-detail">{row.count}</span>}
      {row.marks.map(({ mark, word }) => (
        <span key={mark.drawing + word} class="timeline-mark">
          <Mark mark={mark} />
          <span>{word}</span>
        </span>
      ))}
      {row.took && <span class="timeline-detail">{row.took}</span>}
      {row.agent && <span class="timeline-detail">{row.agent}</span>}
      {row.launchedBy && <span class="timeline-detail">{row.launchedBy}</span>}
    </>
  );
}

/* A text that unfolds to the command or the file it stands for, with `children` beside it. */
function Unfolding({
  row: { text, spoken, command, isCut, file },
  children,
}: {
  row: TimelineRow;
  children: ComponentChildren;
}) {
  const [open, setOpen] = useState(false);
  return (
    <>
      <button
        type="button"
        class="step-unfold"
        aria-expanded={open ? "true" : "false"}
        onClick={(event) => {
          markUnfolding(event.currentTarget);
          setOpen(!open);
        }}
      >
        <Icon name="fold" />
        {spoken ? (
          <span class="timeline-named">
            <span class="visually-hidden">{spoken}</span>
            <span aria-hidden="true">{text}</span>
          </span>
        ) : (
          <span>{text}</span>
        )}
      </button>
      {children}
      {open && file && <p class="timeline-file">{file}</p>}
      {open && command && (
        <>
          <pre
            class="timeline-command"
            tabIndex={0}
            aria-label="Command"
            data-scrolls=""
          >
            {command}
          </pre>
          {isCut && <span class="timeline-cut">cut at 500 characters</span>}
        </>
      )}
    </>
  );
}
