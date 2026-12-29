/* The rows of one list of changed files, with what stands for those that the list leaves out. */

import type { FileList } from "../payloads.ts";
import { fileKey, moreFilesText } from "../rules/task-changes.ts";
import { pressFile, readFile } from "../step-changes.ts";
import type { StepChanges } from "../stores/step-work.ts";
import { ChangedFile } from "./changed-file.tsx";
import { DrawnOnChange } from "./drawn-on-change.ts";

type ChangedFilesProps = {
  list: FileList;
  /** The task whose part of a phase the list is; null for a list of its own. */
  task: string | null;
  /** Whether no diff can be asked for, since the list cannot be named to the server. */
  isFixed?: boolean;
  unfoldedFiles: StepChanges["unfoldedFiles"];
  answers: StepChanges["files"];
};

export class ChangedFiles extends DrawnOnChange<ChangedFilesProps> {
  private readonly press = (path: string): void =>
    pressFile(path, this.props.task);

  private readonly readAgain = (path: string): void =>
    readFile(path, this.props.task);

  override render({
    list: { files, moreFiles },
    task,
    isFixed,
    unfoldedFiles,
    answers,
  }: ChangedFilesProps) {
    const more = moreFilesText(moreFiles);
    if (!files.length && !more) return <p>No files changed.</p>;
    return (
      <>
        <ul class="changed-files">
          {files.map((file) => {
            const key = fileKey(task, file.path);
            return (
              <ChangedFile
                key={key}
                file={file}
                isFixed={isFixed}
                isUnfolded={unfoldedFiles.has(key)}
                answer={answers.get(key)}
                onPress={this.press}
                onReadAgain={this.readAgain}
              />
            );
          })}
        </ul>
        {more && <p>{more}</p>}
      </>
    );
  }
}
