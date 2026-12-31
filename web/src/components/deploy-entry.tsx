/* The sheet of the one deploy that is open by itself. It follows the queue on its own. */

import { createRef } from "preact";
import type { ComponentChildren } from "preact";
import { useLayoutEffect, useRef } from "preact/hooks";

import { queueShown } from "../deploy-form.ts";
import {
  changeNoteDraft,
  dropNoteDraft,
  editNote,
  pressEntry,
  pressKey,
  saveNote,
} from "../deploys-presses.ts";
import { focusIfSeen } from "../focus.ts";
import { deploysNow } from "../kept-clock.ts";
import { closeEntry } from "../opened-deploy.ts";
import type { DeployEntry, DeployJob, DeployRun } from "../payloads.ts";
import {
  deployRef,
  deployTitle,
  githubLines,
  githubUrl,
  jobChip,
  jobWords,
  lineWords,
  noteFits,
  pressesOf,
  resendable,
  runLabel,
  runWords,
} from "../rules/deploys.ts";
import { displayedTitle, sessionOf } from "../sessions.ts";
import * as DeploysStore from "../stores/deploys.ts";
import { DeployNoteField } from "./deploy-note-field.tsx";
import {
  ChipOf,
  DeployState,
  DeployWords,
  EntryPresses,
  hasPresses,
  RunState,
  SessionButton,
  TimeLeft,
  Waiter,
} from "./deploy-parts.tsx";
import { hostHeld } from "./host-held.ts";
import { OutsideLink, SafeLink, Since } from "./row-parts.tsx";
import { Sheet } from "./sheet.tsx";
import { rowElement } from "./tracked-row.ts";

const WIDTH = 640;

const dialog = createRef<HTMLDialogElement>();
const body = createRef<HTMLDivElement>();

export function deployRowId(id: string): string {
  return "deploy-row-" + id;
}

function isTypedInEntry(element: Element | null): boolean {
  return (
    element instanceof HTMLTextAreaElement &&
    !!dialog.current?.contains(element)
  );
}

/* What scrolls gets the focus, so that the keys scroll it. */
function focusEntrySheet(): void {
  body.current?.focus({ preventScroll: true });
}

/* One step out of the sheet: out of the field of the note first. */
export function leaveEntry(): void {
  if (isTypedInEntry(document.activeElement)) focusEntrySheet();
  else closeEntry();
}

/* `timeLabels` is another number when it is to say anew how long ago something was. */
export function DeployEntrySheet(_: { timeLabels: number }) {
  const opened = DeploysStore.opened.value;
  const entry = queueShown()?.entries.find(({ id }) => id === opened) ?? null;
  const presses = entry ? pressesOf(entry) : [];
  useFocusOf(entry?.id ?? null);
  return (
    <Sheet
      id="deploy-entry"
      label={entry ? deployTitle(entry) : ""}
      open={entry !== null}
      over="pane"
      width={WIDTH}
      dialogRef={dialog}
      bodyRef={body}
      head={
        <>
          <span
            class={
              "sheet-kind" + (entry?.section === "waiting" ? " waits" : "")
            }
          >
            Deploy
          </span>
          {entry && <span class="sheet-id">{deployRef(entry)}</span>}
        </>
      }
      foot={
        entry &&
        hasPresses(entry, presses) && (
          <EntryPresses entry={entry} presses={presses} />
        )
      }
      onClose={closeEntry}
      onEscape={leaveEntry}
    >
      {entry && <EntryContent key={entry.id} entry={entry} />}
    </Sheet>
  );
}

/* An opened sheet takes the focus, and a closed one gives it to the row that it was opened from. */
function useFocusOf(id: string | null): void {
  const last = useRef<string | null>(null);
  useLayoutEffect(() => {
    const left = last.current;
    last.current = id;
    if (id !== null) focusEntrySheet();
    else if (left !== null)
      focusIfSeen(rowElement(deployRowId(left)), { preventScroll: true });
  }, [id]);
}

function EntryContent({ entry }: { entry: DeployEntry }) {
  return (
    <>
      <h2 class="sheet-title">{deployTitle(entry)}</h2>
      <div class="row">
        <DeployState entry={entry} />
        <TimeLeft entry={entry} />
        <SafeLink
          url={entry.url}
          label={"Open " + deployRef(entry)}
          otherwise={deployRef(entry)}
        />
      </div>
      <DeployWords entry={entry} />
      <Note entry={entry} />
      <Asked entry={entry} />
      <OnGithub entry={entry} />
      <Runs entry={entry} />
      <Signals entry={entry} />
      <Lines entry={entry} />
      <Waiting entry={entry} />
    </>
  );
}

function Note({ entry }: { entry: DeployEntry }) {
  const { id, note, can } = entry;
  const draft = DeploysStore.noteDrafts.value[id];
  const saving = !!DeploysStore.pressing.value[pressKey(id, "note")];
  /* What is typed stays in sight also when the note can no longer be changed. */
  if (draft === undefined)
    return can.includes("note") ? (
      <div class="row">
        <button type="button" class="btn quiet" onClick={() => editNote(entry)}>
          {note ? "Edit note" : "Add a note"}
        </button>
      </div>
    ) : null;
  return (
    <form
      class="deploy-note-form"
      onSubmit={(event) => {
        event.preventDefault();
        if (noteFits(draft)) void saveNote(id);
      }}
    >
      <DeployNoteField
        id="deploy-entry-note"
        label="Note for the hub"
        value={draft}
        disabled={saving}
        onInput={(text) => changeNoteDraft(id, text)}
      />
      <div class="row">
        <button
          type="submit"
          class="btn primary"
          disabled={saving || !noteFits(draft)}
          {...hostHeld()}
        >
          Save note
        </button>
        <button
          type="button"
          class="btn quiet"
          disabled={saving}
          onClick={() => dropNoteDraft(id)}
        >
          Cancel
        </button>
      </div>
    </form>
  );
}

function Asked({
  entry: { requestedBy, requestedAt, finishedAt, offeredBy },
}: {
  entry: DeployEntry;
}) {
  const offering = offeredBy ? sessionOf(offeredBy) : undefined;
  return (
    <>
      <p class="hint">
        {requestedBy === "hub"
          ? "Added in the hub's terminal"
          : "Requested by you"}{" "}
        <Since iso={requestedAt} />
        {finishedAt && (
          <>
            {" · Finished "}
            <Since iso={finishedAt} />
          </>
        )}
      </p>
      {offering && (
        <div class="row">
          <span class="hint">Offered by</span>
          <SessionButton sid={offering.id} name={displayedTitle(offering)} />
        </div>
      )}
    </>
  );
}

function Runs({ entry }: { entry: DeployEntry }) {
  const { runs } = entry;
  if (!runs.length) return null;
  return (
    <Part title="Runs">
      {runs.map((run, index) =>
        run.name ? (
          <ReadRun key={index} run={run} name={run.name} entry={entry} />
        ) : (
          <li key={index} class="row">
            <SafeLink
              url={run.url}
              label={runLabel(run)}
              otherwise={runLabel(run)}
            />
            <RunState run={run} />
            {run.stage && <span class="hint">{run.stage}</span>}
          </li>
        ),
      )}
    </Part>
  );
}

/* A run that was read on GitHub. Its jobs say how it stands, and what the hub wrote of it may be
   older than they are. */
function ReadRun({
  run,
  name,
  entry,
}: {
  run: DeployRun;
  name: string;
  entry: DeployEntry;
}) {
  const { url, stage, jobs } = run;
  const words = runWords(run, entry, deploysNow());
  return (
    <li class="deploy-read-run">
      <div class="row">
        <h4>
          <GithubLink url={url} label={name} />
        </h4>
        {!jobs && <RunState run={run} />}
        {!jobs && stage && <span class="hint">{stage}</span>}
      </div>
      {words && <p class="hint">{words}</p>}
      {jobs && (
        <ul role="list">
          {jobs.map((job, index) => (
            <Job key={index} job={job} entry={entry} />
          ))}
        </ul>
      )}
    </li>
  );
}

function Job({ job, entry }: { job: DeployJob; entry: DeployEntry }) {
  const { name, state, url } = job;
  const words = jobWords(job, entry, deploysNow());
  const isFailed = state === "failed";
  const isOpenedBelow = isFailed && !!githubUrl(url);
  return (
    <li>
      <div class="deploy-job-head">
        {isFailed ? <span>{name}</span> : <GithubLink url={url} label={name} />}
        <ChipOf chip={jobChip(job)} />
      </div>
      {(words || isOpenedBelow) && (
        <div class="row">
          {words && <span class="hint">{words}</span>}
          {isOpenedBelow && (
            <GithubLink url={url} label="Open the failed job" />
          )}
        </div>
      )}
    </li>
  );
}

/* The label alone where the address is none of GitHub. */
function GithubLink({ url, label }: { url?: string; label: string }) {
  const href = githubUrl(url);
  return href ? (
    <OutsideLink href={href} label={label} />
  ) : (
    <span>{label}</span>
  );
}

function OnGithub({ entry }: { entry: DeployEntry }) {
  const lines = githubLines(entry, deploysNow(), Date.now());
  if (!lines.length) return null;
  return (
    <Part title="On GitHub">
      {lines.map((line) => (
        <li key={line}>{line}</li>
      ))}
    </Part>
  );
}

function Signals({ entry: { signals } }: { entry: DeployEntry }) {
  if (!signals.length) return null;
  return (
    <Part title="Your signals">
      {signals.map(({ at, before }) => (
        <li key={at}>
          Go on, before: {before} <Since iso={at} />
        </li>
      ))}
    </Part>
  );
}

function Lines({ entry }: { entry: DeployEntry }) {
  const { id, lines } = entry;
  if (!lines.length && !resendable(entry)) return null;
  return (
    <Part title="Typed to the hub">
      {lines.map((line, index) => {
        const { what, before, after } = lineWords(line);
        return (
          <li key={index}>
            <GithubLink url={line.url} label={what} />: {before}{" "}
            <Since iso={line.at} />
            {after}
          </li>
        );
      })}
      {resendable(entry) && (
        <li class="deploy-resend">
          <button
            type="button"
            class="btn quiet"
            disabled={!!DeploysStore.pressing.value[pressKey(id, "resend")]}
            onClick={() => pressEntry(entry, "resend")}
            {...hostHeld()}
          >
            Send again
          </button>
        </li>
      )}
    </Part>
  );
}

function Waiting({ entry: { waiting } }: { entry: DeployEntry }) {
  if (!waiting?.length) return null;
  return (
    <Part title="Who waits" listClass="deploy-waiters">
      {waiting.map((waiter) => (
        <li key={waiter.sid + waiter.for} class="row">
          <Waiter waiter={waiter} />
        </li>
      ))}
    </Part>
  );
}

function Part({
  title,
  listClass,
  children,
}: {
  title: string;
  listClass?: string;
  children: ComponentChildren;
}) {
  return (
    <section class="deploy-part">
      <h3>{title}</h3>
      <ul role="list" class={listClass}>
        {children}
      </ul>
    </section>
  );
}
