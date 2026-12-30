/* What every form that starts a Claude Code has: the choice among a few, the switch of the terminal
   window, and what it says of a start that cannot be made or failed. */

import type { StartWay } from "../rules/start-window.ts";
import { NoticeBox } from "./marks.tsx";
import { Switch } from "./switch.tsx";

/* A row that holds a choice of one of `values`, as joined segments over their radio buttons. `note`
   stands under the value it belongs to. */
export function Choice({
  name,
  label,
  values,
  chosen,
  note,
  id,
  hidden,
}: {
  name: string;
  label: string;
  values: string[];
  chosen: string | undefined;
  note?: { value: string; text: string };
  id?: string;
  hidden?: boolean;
}) {
  const labelId = name + "-label";
  return (
    <div
      class="start-field"
      id={id}
      role="radiogroup"
      aria-labelledby={labelId}
      hidden={hidden}
    >
      <span class="start-label" id={labelId}>
        {label}
      </span>
      <div class="segments">
        {values.map((value) => (
          <label key={value} class="segment">
            <input
              type="radio"
              name={name}
              value={value}
              defaultChecked={value === chosen}
            />
            <span>
              {value}
              {note?.value === value && (
                <>
                  {" "}
                  <span class="segment-note">{note.text}</span>
                </>
              )}
            </span>
          </label>
        ))}
      </div>
    </div>
  );
}

/* The value chosen in the form's choice `name`, "" where there is none to choose. */
export function chosenIn(form: HTMLFormElement, name: string): string {
  const value = new FormData(form).get(name);
  return typeof value === "string" ? value : "";
}

export function WindowSwitch({
  id,
  on,
  busy,
  onSwitch,
}: {
  id: string;
  on: boolean;
  busy?: boolean;
  onSwitch: (on: boolean) => void;
}) {
  return (
    <div class="start-field">
      <div class="start-window">
        <label class="start-window-label">
          <Switch id={id} on={on} busy={busy} onSwitch={onSwitch} />
          Open a terminal window
        </label>
        {!on && (
          <p class="hint">
            The session runs without a window. Use it from the board, or join it
            later with <code>agent-board attach</code>.
          </p>
        )}
      </div>
    </div>
  );
}

/* Why a session cannot be started the way chosen, or what to know before it is. */
export function OfferNotice({
  way,
  noticeId,
}: {
  way: StartWay;
  noticeId: string;
}) {
  if (!way.available)
    return (
      <NoticeBox tone="bad">
        {"Sessions cannot be started right now" +
          (way.reason ? ": " + way.reason : "")}
      </NoticeBox>
    );
  return way.notice ? (
    <NoticeBox tone="warn" id={noticeId}>
      {way.notice}
    </NoticeBox>
  ) : null;
}

/* Why a start failed, and what it said while failing. */
export function StartFailure({
  failure,
  output,
  role,
}: {
  failure: string;
  output?: string;
  role?: "alert";
}) {
  return (
    <>
      <NoticeBox tone="bad" role={role}>
        {failure}
      </NoticeBox>
      {!!output && (
        <pre class="start-output" tabIndex={0}>
          {output}
        </pre>
      )}
    </>
  );
}

export function OfferUnread({ problem }: { problem: string }) {
  return (
    <NoticeBox tone="bad">
      {"Could not ask the board server whether a session can be started: " +
        problem}
    </NoticeBox>
  );
}
