/* The block "Changes" of a task's sheet: which files it has changed, each with its diff. Folded until
   the user wants it. Like the blocks above it, it follows its store by itself. */

import { Component, createRef } from "preact";
import type { RefObject } from "preact";

import type { TaskChanges, TaskTimeline } from "../payloads.ts";
import {
  changedHead,
  editedHead,
  hasChangedSince,
  isPassing,
  moreFilesText,
  NOT_SENT,
  SWITCHED_OFF,
  unavailableText,
} from "../rules/task-changes.ts";
import { withEarlier } from "../rules/task-timeline.ts";
import {
  foldChanges,
  pressFile,
  readChanges,
  readFile,
} from "../step-changes.ts";
import * as StepWorkStore from "../stores/step-work.ts";
import type { StepChanges as Changes } from "../stores/step-work.ts";
import { ChangedFile, Counts } from "./changed-file.tsx";
import { DrawnOnChange } from "./drawn-on-change.ts";
import { Icon } from "./marks.tsx";
import { SafeLink } from "./row-parts.tsx";

/* How many files in sight are remembered: some of them may be gone after a reading. */
const REMEMBERED = 8;

/* What the sheet showed before a change of the block. */
type Place = {
  /** The files in sight, each with where its top was. */
  files: { element: Element; top: number }[];
  /** The block's lower end, where all of it was above what is in sight. */
  bottom: number | null;
};

type Before = {
  /** Null where nothing above the reader's place can change. */
  place: Place | null;
  /** Whether the button to read again had the focus. */
  isOnButton: boolean;
};

type StepChangesProps = {
  inProgress: boolean;
  /** What scrolls the sheet. */
  scroller: RefObject<HTMLElement | null>;
};

export class StepChanges extends Component<StepChangesProps> {
  private readonly section = createRef<HTMLElement>();
  private readonly list = createRef<HTMLUListElement>();
  private readonly unfold = createRef<HTMLButtonElement>();
  private readonly again = createRef<HTMLButtonElement>();

  override getSnapshotBeforeUpdate(): Before {
    return {
      place: this.placeNow(),
      isOnButton:
        !!this.again.current && document.activeElement === this.again.current,
    };
  }

  override componentDidUpdate(
    _props: unknown,
    _state: unknown,
    { place, isOnButton }: Before,
  ): void {
    if (place) this.keepPlace(place);
    if (isOnButton && !this.again.current)
      this.unfold.current?.focus({ preventScroll: true });
  }

  private placeNow(): Place | null {
    const scroller = this.props.scroller.current;
    const section = this.section.current?.getBoundingClientRect();
    if (!scroller || !section) return null;
    const { top, bottom } = scroller.getBoundingClientRect();
    if (section.top >= top) return null;
    if (section.bottom <= top) return { files: [], bottom: section.bottom };
    const files: Place["files"] = [];
    for (const element of this.list.current?.children ?? []) {
      const rect = element.getBoundingClientRect();
      if (rect.top >= bottom || files.length === REMEMBERED) break;
      if (rect.bottom > top) files.push({ element, top: rect.top });
    }
    return { files, bottom: null };
  }

  /* Makes up for what the browser's own scroll anchoring has left. */
  private keepPlace({ files, bottom }: Place): void {
    const kept = files.find(({ element }) => element.isConnected);
    const section = this.section.current?.getBoundingClientRect();
    let moved = 0;
    if (kept) moved = kept.element.getBoundingClientRect().top - kept.top;
    else if (bottom !== null && section) moved = section.bottom - bottom;
    if (moved)
      this.props.scroller.current?.scrollBy({
        top: moved,
        behavior: "instant",
      });
  }

  override render({ inProgress }: StepChangesProps) {
    const work = StepWorkStore.work.value;
    if (!work || work.timeline.state === "none") return null;
    const { changes } = work;
    if (changes.request === "none") return null;
    const timeline =
      work.timeline.state === "told"
        ? withEarlier(work.timeline.answer, work.earlierPages)
        : null;
    if (timeline?.setting === "off")
      return (
        <section class="step-work">
          <h3>Changes</h3>
          <p>{SWITCHED_OFF}</p>
        </section>
      );
    const { isUnfolded, list } = changes;
    return (
      <section ref={this.section} class="step-work">
        <h3 class="changes-head">
          <button
            ref={this.unfold}
            type="button"
            class="step-unfold"
            aria-expanded={isUnfolded ? "true" : "false"}
            onClick={foldChanges}
          >
            <Icon name="fold" />
            <span>Changes</span>
          </button>
          <Head list={list} timeline={timeline} inProgress={inProgress} />
        </h3>
        <Status
          changes={changes}
          lines={
            work.timeline.state === "told" ? work.timeline.answer.lines : []
          }
          buttonRef={this.again}
        />
        {isUnfolded && list && (
          <>
            <Origin list={list} />
            <ChangedFiles
              list={list}
              unfoldedFiles={changes.unfoldedFiles}
              answers={changes.files}
              listRef={this.list}
            />
          </>
        )}
      </section>
    );
  }
}

/* What the agents edited, until git has counted what was changed. */
function Head({
  list,
  timeline,
  inProgress,
}: {
  list: TaskChanges | null;
  timeline: TaskTimeline | null;
  inProgress: boolean;
}) {
  if (list) {
    const { files, notCounted, ...counts } = changedHead(list.sum);
    return (
      <span class="timeline-head">
        {files} <Counts counts={counts} />
        {notCounted}
      </span>
    );
  }
  const edited = timeline && editedHead(timeline, inProgress);
  return edited ? <span class="timeline-head">{edited}</span> : null;
}

/* How the reading is doing, with the button for another one where that may bring more. */
function Status({
  changes,
  lines,
  buttonRef,
}: {
  changes: Changes;
  lines: TaskTimeline["lines"];
  buttonRef: RefObject<HTMLButtonElement | null>;
}) {
  const { isUnfolded, request, list, unavailable, knownLines } = changes;
  const isAsked = request === "asked";
  let text = "";
  let canReadAgain = false;
  if (isAsked || request === "notAsked") {
    if (isUnfolded) text = "Reading the changes…";
    canReadAgain = isAsked && !!list;
  } else if (request === "failed") {
    text = NOT_SENT;
    canReadAgain = true;
  } else if (unavailable) {
    text = unavailableText(unavailable);
    canReadAgain = isPassing(unavailable);
  } else if (knownLines && hasChangedSince(knownLines, lines)) {
    text = "Changed since";
    canReadAgain = true;
  }
  if (!text && !canReadAgain) return null;
  return (
    <div class="changes-status">
      <span role="status">{text}</span>
      {canReadAgain && (
        <button
          ref={buttonRef}
          type="button"
          class="btn quiet small"
          aria-disabled={isAsked ? "true" : undefined}
          onClick={readChanges}
        >
          Read again
        </button>
      )}
    </div>
  );
}

function Origin({ list: { from, subject, url } }: { list: TaskChanges }) {
  if (from === "workingFiles") return <p>not committed yet</p>;
  if (!subject) return null;
  return (
    <p class="changes-origin">
      <SafeLink url={url} label={subject} otherwise={subject} />
    </p>
  );
}

type ChangedFilesProps = {
  list: TaskChanges;
  unfoldedFiles: Changes["unfoldedFiles"];
  answers: Changes["files"];
  listRef: RefObject<HTMLUListElement | null>;
};

class ChangedFiles extends DrawnOnChange<ChangedFilesProps> {
  override render({
    list: { files, moreFiles },
    unfoldedFiles,
    answers,
    listRef,
  }: ChangedFilesProps) {
    const more = moreFilesText(moreFiles);
    if (!files.length && !more) return <p>No files changed.</p>;
    return (
      <>
        <ul ref={listRef} class="changed-files">
          {files.map((file) => (
            <ChangedFile
              key={file.path}
              file={file}
              isUnfolded={unfoldedFiles.has(file.path)}
              answer={answers.get(file.path)}
              onPress={pressFile}
              onReadAgain={readFile}
            />
          ))}
        </ul>
        {more && <p>{more}</p>}
      </>
    );
  }
}
