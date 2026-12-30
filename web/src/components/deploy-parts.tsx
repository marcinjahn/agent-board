/* What is shown of a deploy both in its row and in its sheet. */

import { Fragment } from "preact";
import { useLayoutEffect, useRef } from "preact/hooks";

import { askEntry, pressEntry, pressKey } from "../deploys-presses.ts";
import { openSession } from "../open-session.ts";
import type { DeployEntry, DeployRun } from "../payloads.ts";
import {
  deployChip,
  NOT_STOPPED,
  pressesOf,
  runChip,
  waitWords,
} from "../rules/deploys.ts";
import type { Chip, EntryPress, PressWords } from "../rules/deploys.ts";
import { writeFragment } from "../rules/fragment.ts";
import * as DeploysStore from "../stores/deploys.ts";
import { FreeParagraph, RefusalLine, Since } from "./row-parts.tsx";

export function ChipOf({ chip: [tone, text] }: { chip: Chip }) {
  return <span class={"chip " + tone}>{text}</span>;
}

export function DeployState({ entry }: { entry: DeployEntry }) {
  return <ChipOf chip={deployChip(entry.state)} />;
}

export function RunState({ run }: { run: DeployRun }) {
  const chip = runChip(run);
  return chip && <ChipOf chip={chip} />;
}

export function SessionButton({ sid, name }: { sid: string; name: string }) {
  return (
    <button
      type="button"
      class="btn quiet small deploy-session"
      onClick={() => openSession(sid)}
    >
      {name}
    </button>
  );
}

/* What the entry waits for and what was said about it, by the user and by the hub. */
export function DeployWords({ entry }: { entry: DeployEntry }) {
  const { hold, note, hubNote, question } = entry;
  const waits = waitWords(entry);
  return (
    <>
      {waits && (
        <p class="deploy-waits">
          {waits} {hold && <Since iso={hold.since} />}
        </p>
      )}
      <FreeParagraph text={note?.text} prefix="Your note: " />
      <FreeParagraph text={hubNote} prefix="The hub: " />
      {question && (
        <a
          class="deploy-question"
          href={
            "#" +
            writeFragment({
              sid: question.sid,
              place: "items",
              item: question.item,
            })
          }
        >
          Open the hub's question
        </a>
      )}
    </>
  );
}

/* Whether there is anything for `EntryPresses` to draw. */
export function hasPresses(entry: DeployEntry): boolean {
  return pressesOf(entry).length > 0 || !!DeploysStore.refusals.value[entry.id];
}

/* The key gives the question new buttons, so that a second tap meant for the press before cannot
   confirm it. */
export function EntryPresses({ entry }: { entry: DeployEntry }) {
  const box = useRef<HTMLDivElement>(null);
  /* Whether the press that is asked about, or was, had been pressed here. */
  const pressedHere = useRef(false);
  const presses = pressesOf(entry);
  const confirming = DeploysStore.confirming.value;
  const asked = presses.find(
    ({ press }) => pressKey(entry.id, press) === confirming,
  );
  const busy = presses.some(
    ({ press }) => DeploysStore.pressing.value[pressKey(entry.id, press)],
  );
  const ask = (press: EntryPress | null) => {
    pressedHere.current = true;
    askEntry(entry, press);
  };

  /* The pressed button is gone, and the focus with it. */
  useLayoutEffect(() => {
    if (pressedHere.current)
      box.current?.querySelector("button")?.focus({ preventScroll: true });
    pressedHere.current = false;
  }, [asked?.press]);

  return (
    <div ref={box} class="row deploy-presses">
      <Fragment key={asked?.press ?? "presses"}>
        {asked ? (
          <>
            <button
              type="button"
              class="btn quiet danger"
              onClick={() => pressEntry(entry, asked.press)}
            >
              {asked.question}
            </button>
            <button type="button" class="btn quiet" onClick={() => ask(null)}>
              Cancel
            </button>
            <p class="entry-says">{NOT_STOPPED}</p>
          </>
        ) : (
          presses.map((words) => (
            <PressButton
              key={words.press}
              words={words}
              busy={busy}
              onPress={() =>
                words.question
                  ? ask(words.press)
                  : pressEntry(entry, words.press)
              }
            />
          ))
        )}
      </Fragment>
      <RefusalLine text={DeploysStore.refusals.value[entry.id] ?? null} />
    </div>
  );
}

function PressButton({
  words: { press, label },
  busy,
  onPress,
}: {
  words: PressWords;
  busy: boolean;
  onPress: () => void;
}) {
  return (
    <button
      type="button"
      class={press === "go_on" ? "btn primary" : "btn quiet"}
      disabled={busy}
      onClick={onPress}
    >
      {label}
    </button>
  );
}
