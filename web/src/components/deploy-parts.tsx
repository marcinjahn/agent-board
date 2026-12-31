/* What is shown of a deploy both in its row and in its sheet. */

import { Fragment } from "preact";
import { useLayoutEffect, useRef } from "preact/hooks";

import { askDeploy, deployAgain, isAsked } from "../deploy-form.ts";
import { askEntry, pressEntry, pressKey } from "../deploys-presses.ts";
import { deploysNow } from "../kept-clock.ts";
import { openSession } from "../open-session.ts";
import type {
  DeployEntry,
  DeployReading,
  DeployRun,
  DeployWaiter,
} from "../payloads.ts";
import {
  deployChip,
  leftWords,
  NOT_STOPPED,
  pressesOf,
  runChip,
  waitsForWords,
  waitWords,
} from "../rules/deploys.ts";
import type {
  Chip,
  DeployTarget,
  EntryPress,
  ItemDeploy,
  PressWords,
} from "../rules/deploys.ts";
import { writeFragment } from "../rules/fragment.ts";
import { displayedTitle, sessionOf } from "../sessions.ts";
import * as DeploysStore from "../stores/deploys.ts";
import { hostHeld } from "./host-held.ts";
import { FreeParagraph, RefusalLine, Since } from "./row-parts.tsx";

export function ChipOf({ chip: [tone, text] }: { chip: Chip }) {
  return <span class={"chip " + tone}>{text}</span>;
}

export function DeployState({ entry }: { entry: DeployEntry }) {
  return <ChipOf chip={deployChip(entry.state)} />;
}

export function TimeLeft({ entry }: { entry: DeployReading }) {
  const words = leftWords(entry, deploysNow());
  return words ? <span class="deploy-left">{words}</span> : null;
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

/* A session that waits for a pull request, its name the way to it. */
export function Waiter({ waiter }: { waiter: DeployWaiter }) {
  const session = sessionOf(waiter.sid);
  const name = session
    ? displayedTitle(session)
    : (waiter.title ?? "A session");
  return (
    <>
      <SessionButton sid={waiter.sid} name={name} />
      <span>{waitsForWords(waiter)}</span>
    </>
  );
}

/* Opens the form for a pull request that has no entry in the queue. `name` tells it from the others of
   a list. */
export function DeployButton({
  target,
  name,
}: {
  target: DeployTarget;
  name?: string;
}) {
  return (
    <button
      type="button"
      class="btn"
      aria-label={name}
      disabled={isAsked(target.url)}
      onClick={() => askDeploy(target)}
    >
      Deploy
    </button>
  );
}

/* How the deploy of a pull request among the items stands, with the way to its entry. */
export function ItemDeployState({
  deploy,
  url,
}: {
  deploy: ItemDeploy;
  url: string;
}) {
  if (!deploy.can)
    return (
      <>
        <ChipOf chip={deployChip(deploy.state)} />
        <a
          class="deploy-question"
          href={"#" + writeFragment({ sid: null, entry: deploy.id })}
        >
          Open the deploy
        </a>
      </>
    );
  if (Object.hasOwn(DeploysStore.requests.value, url))
    return <ChipOf chip={deployChip("requested")} />;
  return deploy.offered ? <span class="hint">offered for deploy</span> : null;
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
export function hasPresses(
  entry: DeployEntry,
  presses: readonly PressWords[],
): boolean {
  return presses.length > 0 || !!DeploysStore.refusals.value[entry.id];
}

/* `presses` are those of the entry that are offered here. The key gives the question new buttons, so that a second tap meant for the press before cannot
   confirm it. */
export function EntryPresses({
  entry,
  presses,
}: {
  entry: DeployEntry;
  presses: readonly PressWords[];
}) {
  const box = useRef<HTMLDivElement>(null);
  /* Whether the press that is asked about, or was, had been pressed here. */
  const pressedHere = useRef(false);
  const confirming = DeploysStore.confirming.value;
  const asked = presses.find(
    ({ press }) => pressKey(entry.id, press) === confirming,
  );
  const busy =
    isAsked(entry.url) ||
    pressesOf(entry).some(
      ({ press }) => DeploysStore.pressing.value[pressKey(entry.id, press)],
    );
  const ask = (press: EntryPress | null) => {
    pressedHere.current = true;
    askEntry(entry, press);
  };
  const go = (press: EntryPress) => {
    if (press === "deploy_again") deployAgain(entry);
    else pressEntry(entry, press);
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
              onClick={() => go(asked.press)}
              {...hostHeld()}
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
                words.question ? ask(words.press) : go(words.press)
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
  words: { press, label, question },
  busy,
  onPress,
}: {
  words: PressWords;
  busy: boolean;
  onPress: () => void;
}) {
  const sendsAtOnce = !question && press !== "deploy_again";
  return (
    <button
      type="button"
      class={press === "go_on" ? "btn primary" : "btn quiet"}
      disabled={busy}
      onClick={onPress}
      {...(sendsAtOnce ? hostHeld() : {})}
    >
      {label}
    </button>
  );
}
