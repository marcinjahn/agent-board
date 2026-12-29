/* The files of a phase's sheet: over the whole phase, or under the commit of each task. Both come in
   one answer, so the switch between them asks nothing. */

import type { PhaseChanges } from "../payloads.ts";
import { commitHeading } from "../rules/phase-work.ts";
import { isOnRequest, signed } from "../rules/task-changes.ts";
import { showByTask } from "../step-changes.ts";
import type { StepChanges } from "../stores/step-work.ts";
import { Counts } from "./changed-file.tsx";
import { ChangedFiles } from "./changed-files.tsx";
import { SafeLink } from "./row-parts.tsx";
import { Switch } from "./switch.tsx";

type Props = {
  list: PhaseChanges;
  changes: StepChanges;
};

export function PhaseFiles({ list, changes }: Props) {
  const { isByTask, unfoldedFiles, files: answers } = changes;
  return (
    <>
      <label class="changes-switch">
        <span>By task</span>
        <Switch on={isByTask} onSwitch={showByTask} />
      </label>
      {isByTask ? (
        list.tasks.map((commit, index) => (
          <CommitFiles
            key={index}
            commit={commit}
            unfoldedFiles={unfoldedFiles}
            answers={answers}
          />
        ))
      ) : (
        <ChangedFiles
          list={list}
          task={null}
          unfoldedFiles={unfoldedFiles}
          answers={answers}
        />
      )}
    </>
  );
}

function CommitFiles({
  commit,
  unfoldedFiles,
  answers,
}: {
  commit: PhaseChanges["tasks"][number];
  unfoldedFiles: StepChanges["unfoldedFiles"];
  answers: StepChanges["files"];
}) {
  const heading = commitHeading(commit);
  const isUnnamed = commit.task === undefined;
  return (
    <section class="changes-commit">
      <h4 class="changes-origin">
        <SafeLink url={commit.url} label={heading} otherwise={heading} />{" "}
        <Counts counts={signed(commit.sum.added, commit.sum.removed)} />
      </h4>
      {isUnnamed && commit.files.some(isOnRequest) && (
        <p class="changes-note">
          The diffs of these files are shown with “By task” off.
        </p>
      )}
      <ChangedFiles
        list={commit}
        task={commit.task ?? null}
        isFixed={isUnnamed}
        unfoldedFiles={unfoldedFiles}
        answers={answers}
      />
    </section>
  );
}
