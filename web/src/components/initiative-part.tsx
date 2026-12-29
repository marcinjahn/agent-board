/* The initiative in the place of its own: what the plan comes to, then its phases in groups, each
   with its tasks under it. */

import { useRef } from "preact/hooks";

import { changeFold } from "../folds.ts";
import { openRow } from "../opened-row.ts";
import { headRowKey } from "../overview-lists.ts";
import type {
  FrameHead,
  InitiativeView,
  ViewEntry,
} from "../overview-lists.ts";
import { isStepRow, isTimed } from "../rules/initiative-section.ts";
import type { GroupKey, StepRow } from "../rules/initiative-section.ts";
import type { StepTools } from "../views/initiative.ts";
import { viewTools } from "./custom-view.tsx";
import type { RowPlace } from "./custom-view.tsx";
import { DrawnOnChange, RowDrawnOnChange } from "./drawn-on-change.ts";
import { FoldedEnd, ListGroup } from "./grouped-list.tsx";
import { ownValues } from "./row-values.ts";
import type { RowValues } from "./row-values.ts";
import { StepPlaceContext } from "./step-row.tsx";
import { useTrackedRow } from "./tracked-row.ts";
import { HeadNotes, titleIdOf } from "./view-frame.tsx";

type InitiativeProps = {
  sid: string;
  shown: InitiativeView;
  values: RowValues;
  timeLabels: number;
};

type StepEntry = ViewEntry & { row: StepRow };

const OPEN_GROUPS: { key: GroupKey; label: string }[] = [
  { key: "waiting", label: "Waiting for you" },
  { key: "work", label: "In work" },
  { key: "next", label: "To come" },
];

export class InitiativePart extends DrawnOnChange<InitiativeProps> {
  override render(props: InitiativeProps) {
    const { sid, shown, timeLabels } = props;
    const { key, view, head, rows, items, empty, failure, end } = shown;
    const drawn = (entry: ViewEntry, timed: boolean) => (
      <DrawnRow
        key={entry.key}
        sid={sid}
        view={view}
        frameKey={key}
        entry={entry}
        items={items}
        values={ownValues(props.values, entry.key)}
        timeLabels={timed ? timeLabels : undefined}
      />
    );
    const steps = rows.filter(isStepEntry);
    const stepsOf = (group: GroupKey) =>
      steps
        .filter(({ row }) => row.group === group)
        .map((entry) => drawn(entry, isTimed(entry.row)));
    const others = rows.filter((entry) => !isStepEntry(entry));
    const current = others.find(({ row }) => kindOf(row) === "current");
    const loading = others.find(({ row }) => kindOf(row) === "loading");
    return (
      <section
        class="plan"
        data-view={view.name}
        aria-labelledby={titleIdOf(key)}
      >
        <div class="plan-head">
          <PlanTitle frameKey={key} head={head} />
          {current && drawn(current, true)}
          {head.notes.length > 0 && (
            <div class="plan-notes">
              <HeadNotes notes={head.notes} />
            </div>
          )}
        </div>
        {empty && <p class="empty">{empty}</p>}
        {loading &&
          (failure === null ? (
            drawn(loading, false)
          ) : (
            <p class="empty">{"The plan could not be loaded: " + failure}</p>
          ))}
        {OPEN_GROUPS.map(({ key: group, label }) => {
          const drawnSteps = stepsOf(group);
          return (
            drawnSteps.length > 0 && (
              <ListGroup key={group} id={"initiative-" + group} label={label}>
                {drawnSteps}
              </ListGroup>
            )
          );
        })}
        {end && (
          <FoldedEnd
            id="initiative-completed"
            label="Completed"
            number={end.count}
            fold={{
              id: "initiative-completed-toggle",
              open: end.open,
              onToggle: (header) =>
                changeFold(sid, view, end.key, !end.open, header),
            }}
          >
            <ul class="grouped-rows" role="list" aria-label="Completed phases">
              {stepsOf("completed")}
            </ul>
          </FoldedEnd>
        )}
      </section>
    );
  }
}

function isStepEntry(entry: ViewEntry): entry is StepEntry {
  return isStepRow(entry.row);
}

function kindOf(row: object): unknown {
  return "kind" in row ? row.kind : null;
}

/* The bar is for the eye alone: the text says it in words. */
function PlanTitle({ frameKey, head }: { frameKey: string; head: FrameHead }) {
  const ref = useRef<HTMLDivElement>(null);
  useTrackedRow(ref, headRowKey(frameKey));
  const { title, count, progress } = head;
  return (
    <div class="plan-title" ref={ref}>
      <h2 id={titleIdOf(frameKey)}>{title}</h2>
      {progress && progress.total > 0 && (
        <span
          class="plan-bar"
          aria-hidden="true"
          style={{ "--share": (progress.done / progress.total).toFixed(2) }}
        />
      )}
      {count !== null && <p class="plan-count">{count}</p>}
    </div>
  );
}

type DrawnRowProps = RowPlace & {
  frameKey: string;
  /** Undefined for a row that says no time. */
  timeLabels: number | undefined;
};

/* No row of a plan draws an item, so a change of the session's items leaves it as it is. */
class DrawnRow extends RowDrawnOnChange<DrawnRowProps> {
  override shouldComponentUpdate(next: DrawnRowProps): boolean {
    return super.shouldComponentUpdate({ ...next, items: this.props.items });
  }

  override render(place: DrawnRowProps) {
    const { sid, view, frameKey, entry } = place;
    const tools: StepTools = {
      ...viewTools(place, () => {}),
      openStep: (key) =>
        openRow(
          { sid, kind: "step", key: frameKey + "/" + key },
          { by: "press" },
        ),
    };
    const onFold = (open: boolean, button: Element) =>
      changeFold(sid, view, entry.row.key, open, button);
    return (
      <StepPlaceContext.Provider value={{ entryKey: entry.key, onFold }}>
        {view.draw(entry.row, tools)}
      </StepPlaceContext.Provider>
    );
  }
}
