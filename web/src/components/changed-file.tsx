/* A file that was changed: its row, and under it the diff that a press unfolds. */

import { createRef } from "preact";

import type { ChangedFile as File, ChangedFileAnswer } from "../payloads.ts";
import {
  DIFF_NOT_SENT,
  isOnRequest,
  isPassing,
  kindWord,
  lineCounts,
  pathParts,
  shownDiff,
  unavailableText,
  whyNoDiff,
} from "../rules/task-changes.ts";
import type { LineCounts } from "../rules/task-changes.ts";
import type { Told } from "../stores/step-work.ts";
import { DrawnOnChange } from "./drawn-on-change.ts";
import { FileDiff } from "./file-diff.tsx";
import { Icon } from "./marks.tsx";
import { markUnfolding } from "./unfolding.ts";

type ChangedFileProps = {
  file: File;
  /** Whether the row offers no diff, whatever the file says of one. */
  isFixed?: boolean;
  isUnfolded: boolean;
  /** What came for the file by itself, if its diff is on request. */
  answer: Told<ChangedFileAnswer> | undefined;
  onPress: (path: string) => void;
  onReadAgain: (path: string) => void;
};

export class ChangedFile extends DrawnOnChange<ChangedFileProps> {
  private readonly button = createRef<HTMLButtonElement>();

  /* The button pressed is gone while the diff is read, so the focus goes to the row. */
  private readonly readAgain = (): void => {
    this.button.current?.focus({ preventScroll: true });
    this.props.onReadAgain(this.props.file.path);
  };

  override render({
    file,
    isFixed,
    isUnfolded,
    answer,
    onPress,
  }: ChangedFileProps) {
    const why = whyNoDiff(file);
    const canUnfold = why === null && !isFixed;
    return (
      <li class="changed-file">
        {canUnfold ? (
          <button
            ref={this.button}
            type="button"
            class="step-unfold changed-row"
            aria-expanded={isUnfolded ? "true" : "false"}
            onClick={(event) => {
              markUnfolding(event.currentTarget);
              onPress(file.path);
            }}
          >
            <Icon name="fold" />
            <RowText file={file} />
          </button>
        ) : (
          <div class="changed-row fixed">
            <RowText file={file} />
          </div>
        )}
        {file.oldPath && <p class="changed-note">from {file.oldPath}</p>}
        {why !== null && <p class="changed-note">{why}</p>}
        {canUnfold &&
          isUnfolded &&
          (isOnRequest(file) ? (
            <AskedDiff answer={answer} onReadAgain={this.readAgain} />
          ) : (
            <Diff file={file} />
          ))}
      </li>
    );
  }
}

function RowText({ file }: { file: File }) {
  const kind = kindWord(file);
  const counts = lineCounts(file);
  return (
    <>
      {kind && <span class="changed-kind">{kind}</span>}
      <Path path={file.path} />
      {counts && <Counts counts={counts} />}
    </>
  );
}

/* Cut at its start for the eye. The hidden text is the whole path in one piece. An empty directory
   would set the baseline of the row, below that of the name. */
function Path({ path }: { path: string }) {
  const { directory, name } = pathParts(path);
  return (
    <span class="changed-path">
      <span class="visually-hidden">{path}</span>
      {directory && (
        <span class="changed-directory" aria-hidden="true">
          <bdi dir="ltr">{directory}</bdi>
        </span>
      )}
      <span class="changed-name" aria-hidden="true">
        {name}
      </span>
    </span>
  );
}

export function Counts({ counts }: { counts: LineCounts }) {
  return (
    <span class="changed-counts">
      <span class="changed-added">{counts.added}</span>{" "}
      <span class="changed-removed">{counts.removed}</span>
    </span>
  );
}

function AskedDiff({
  answer,
  onReadAgain,
}: {
  answer: Told<ChangedFileAnswer> | undefined;
  onReadAgain: () => void;
}) {
  if (!answer || answer.state === "awaited")
    return (
      <p class="changed-note" role="status">
        Reading the diff…
      </p>
    );
  if (answer.state !== "told")
    return <NoDiff why={DIFF_NOT_SENT} onReadAgain={onReadAgain} />;
  if ("file" in answer.answer) return <Diff file={answer.answer.file} />;
  const { unavailable } = answer.answer;
  return (
    <NoDiff
      why={unavailableText(unavailable)}
      onReadAgain={isPassing(unavailable) ? onReadAgain : null}
    />
  );
}

function NoDiff({
  why,
  onReadAgain,
}: {
  why: string;
  onReadAgain: (() => void) | null;
}) {
  return (
    <div class="changed-note changes-status">
      <span role="status">{why}</span>
      {onReadAgain && (
        <button type="button" class="btn quiet small" onClick={onReadAgain}>
          Read again
        </button>
      )}
    </div>
  );
}

function Diff({ file }: { file: File }) {
  const diff = shownDiff(file);
  return "text" in diff ? (
    <FileDiff path={file.path} text={diff.text} />
  ) : (
    <p class="changed-note">{diff.why}</p>
  );
}
