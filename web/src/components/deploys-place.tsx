/* The deploys in place of a session: the hub, then the queue in its sections. They follow the queue on
   their own. */

import type { ComponentChildren } from "preact";
import { useRef } from "preact/hooks";

import { queueShown } from "../deploy-form.ts";
import { acceptHub, startHub } from "../deploys-presses.ts";
import { hostReached, whyNotReached } from "../host-reached.ts";
import { deploysNow } from "../kept-clock.ts";
import { openEntry } from "../opened-deploy.ts";
import type {
  DeployEntry,
  DeployFollowed,
  DeployHub,
  DeployOffer,
} from "../payloads.ts";
import { keepPlace } from "../place.ts";
import {
  claimWords,
  deployChip,
  deployedShown,
  deployRef,
  deployTitle,
  disagreement,
  followedStanding,
  hubLine,
  lastRun,
  notReadOfAll,
  notReadOfRow,
  rowPressesOf,
  sectionsOf,
  stepsLine,
} from "../rules/deploys.ts";
import type { DeployRequest, QueueShown } from "../rules/deploys.ts";
import { isPullStateKnown } from "../rules/row-lines.ts";
import { displayedTitle, sessionOf } from "../sessions.ts";
import * as BoardStore from "../stores/board.ts";
import * as DeploysStore from "../stores/deploys.ts";
import * as LayoutStore from "../stores/layout.ts";
import { deployRowId } from "./deploy-entry.tsx";
import {
  ChipOf,
  DeployButton,
  DeployState,
  DeployWords,
  EntryPresses,
  hasPresses,
  SessionButton,
  TimeLeft,
  Waiter,
} from "./deploy-parts.tsx";
import { DeploySteps } from "./deploy-steps.tsx";
import {
  FoldedEnd,
  ListGroup,
  ListRow,
  MoreRow,
  PlainRow,
} from "./grouped-list.tsx";
import { hostHeld } from "./host-held.ts";
import { NoticeBox } from "./marks.tsx";
import {
  FreeParagraph,
  PullRequestChips,
  RefusalLine,
  Since,
} from "./row-parts.tsx";
import { useTrackedRow } from "./tracked-row.ts";

/* `timeLabels` is another number when it is to say anew how long ago something was. */
export function DeploysPlace({ timeLabels }: { timeLabels: number }) {
  if (!DeploysStore.chosen.value) return null;
  const answer = DeploysStore.answer.value;
  const queue = queueShown();
  const failed = DeploysStore.readFailed.value;
  return (
    /* Not the id "deploys": the address of the place would name the element, and a browser that goes
       back to that address takes the focus away. */
    <main class="deploys" id="deploys-place">
      <header class="head">
        {/* The bar of a phone has the title. */}
        {LayoutStore.arrangement.value !== "phone" && <h1>Deploys</h1>}
        {answer && <Hub hub={answer.hub} />}
      </header>
      {failed && (
        <NoticeBox tone="bad" id="deploys-failed">
          The deploys could not be read: {failed}
        </NoticeBox>
      )}
      {answer && queue ? (
        <Queue
          {...queue}
          toAccept={answer.hub.toAccept}
          timeLabels={timeLabels}
        />
      ) : (
        !failed && <NoQueue>{awaitedWords()}</NoQueue>
      )}
    </main>
  );
}

/* What a queue that was not read yet waits for. */
function awaitedWords(): string {
  return hostReached() ? "Reading the deploys…" : whyNotReached();
}

/* What stands in place of the queue. */
function NoQueue({ children }: { children: ComponentChildren }) {
  return (
    <div class="deploys-queue">
      <p class="empty items-empty">{children}</p>
    </div>
  );
}

function Hub({ hub }: { hub: DeployHub }) {
  const { words, start, trouble } = hubLine(hub, deploysNow());
  const { sid } = hub;
  return (
    <>
      <div class="state-line" id="deploys-hub">
        <span class={trouble ? "head-trouble bad" : undefined}>{words}</span>
        {sid && <SessionButton sid={sid} name="Open the hub's session" />}
        {start && (
          <button
            type="button"
            class="btn small"
            id="deploys-start-hub"
            disabled={isHubPressed()}
            onClick={startHub}
            {...hostHeld()}
          >
            Start a hub
          </button>
        )}
      </div>
      <RefusalLine
        text={DeploysStore.refusals.value[DeploysStore.HUB] ?? null}
      />
    </>
  );
}

function isHubPressed(): boolean {
  return !!DeploysStore.pressing.value[DeploysStore.HUB];
}

type HubToAccept = NonNullable<DeployHub["toAccept"]>;

function Queue({
  entries,
  offers,
  requested,
  followed = [],
  toAccept,
  timeLabels,
}: QueueShown & { toAccept: HubToAccept | undefined; timeLabels: number }) {
  const { waiting, underWay, deployed } = sectionsOf({ entries });
  if (
    !entries.length &&
    !offers.length &&
    !requested.length &&
    !followed.length &&
    !toAccept
  )
    return <NoQueue>Nothing is queued</NoQueue>;
  return (
    <div class="deploys-queue">
      {notReadOfAll([...entries, ...followed], Date.now()).map((words) => (
        <p key={words} class="hint deploys-not-read">
          {words}
        </p>
      ))}
      {(waiting.length > 0 || toAccept) && (
        <ListGroup id="deploys-waiting" label="Waiting for you">
          {toAccept && <AcceptRow session={toAccept} />}
          {waiting.map((entry) => (
            <EntryRow
              key={entry.id}
              entry={entry}
              timeLabels={timeLabels}
              strong
            />
          ))}
        </ListGroup>
      )}
      {offers.length > 0 && (
        <ListGroup id="deploys-offered" label="Offered">
          {offers.map((offer) => (
            <OfferRow key={offer.url} offer={offer} />
          ))}
        </ListGroup>
      )}
      {underWay.length + requested.length > 0 && (
        <ListGroup id="deploys-under-way" label="Under way">
          {underWay.map((entry, index) => (
            <EntryRow
              key={entry.id}
              entry={entry}
              timeLabels={timeLabels}
              number={index + 1}
            />
          ))}
          {requested.map((request) => (
            <RequestRow key={request.url} request={request} />
          ))}
        </ListGroup>
      )}
      {followed.length > 0 && (
        <ListGroup
          id="deploys-followed"
          label="Not queued: followed for a waiting session"
        >
          {followed.map((pull) => (
            <FollowedRow
              key={pull.url}
              followed={pull}
              timeLabels={timeLabels}
            />
          ))}
        </ListGroup>
      )}
      {deployed.length > 0 && (
        <Deployed deployed={deployed} timeLabels={timeLabels} />
      )}
    </div>
  );
}

function AcceptRow({ session }: { session: HubToAccept }) {
  return (
    <PlainRow
      name={claimWords(session)}
      end={
        <button
          type="button"
          class="btn primary"
          id="deploys-accept-hub"
          disabled={isHubPressed()}
          onClick={() => acceptHub(session.sid)}
          {...hostHeld()}
        >
          Accept
        </button>
      }
    />
  );
}

function EntryRow({
  entry,
  number,
  strong,
}: {
  entry: DeployEntry;
  timeLabels: number;
  number?: number;
  strong?: boolean;
}) {
  const { hold, note, hubNote, question, requestedBy, waits } = entry;
  const now = deploysNow();
  const steps = stepsLine(entry, now);
  const run = steps ? null : lastRun(entry);
  const contradicted = disagreement(entry, now);
  const notRead = notReadOfRow(entry, Date.now());
  const presses = rowPressesOf(entry);
  const pressable = hasPresses(entry, presses);
  const said = !!(hold || note || hubNote || question || waits);
  const byHub = requestedBy === "hub";
  const ref = useRef<HTMLButtonElement>(null);
  useTrackedRow(ref, deployRowId(entry.id));
  return (
    <ListRow
      rowRef={ref}
      id={deployRowId(entry.id)}
      number={
        number === undefined ? undefined : { value: number, word: "Number" }
      }
      strong={strong}
      title={deployTitle(entry)}
      line={
        <>
          <span class="row">
            <DeployState entry={entry} />
            <TimeLeft entry={entry} />
            {steps?.guess && (
              <span class="deploy-guess" aria-hidden="true">
                {steps.guess}
              </span>
            )}
            <span class="grouped-ref">{deployRef(entry)}</span>
            {run && (run.stage || run.chip) && (
              <span class="deploy-run">
                {run.stage && <span>{run.stage}</span>}
                {run.chip && <ChipOf chip={run.chip} />}
              </span>
            )}
          </span>
          {steps && <DeploySteps line={steps} />}
        </>
      }
      chevron
      below={
        (contradicted || notRead || said || byHub || pressable) && (
          <>
            {contradicted && <p class="deploy-github">{contradicted}</p>}
            {notRead && <p class="hint">{notRead}</p>}
            <DeployWords entry={entry} />
            {byHub && <p class="hint">Added in the hub's terminal</p>}
            {pressable && <EntryPresses entry={entry} presses={presses} />}
          </>
        )
      }
      onClick={() => openEntry(entry.id)}
    />
  );
}

/* A pull request that its session offers for a deploy. Its state is the one of the session's item. */
function OfferRow({ offer }: { offer: DeployOffer }) {
  const { sid, item: id, url, title } = offer;
  const session = sessionOf(sid);
  const item = BoardStore.itemsBy.value[sid]?.find((one) => one.id === id);
  return (
    <PlainRow
      name={title || deployRef(offer)}
      line={
        <>
          <span class="row">
            <span class="grouped-ref">{deployRef(offer)}</span>
            {item && isPullStateKnown(item.prState) && (
              <PullRequestChips
                prState={item.prState}
                checks={item.checks}
                finished={false}
              />
            )}
            {session && <span>offered by {displayedTitle(session)}</span>}
          </span>
          <RefusalLine text={DeploysStore.refusals.value[url] ?? null} />
        </>
      }
      end={<DeployButton target={offer} name={"Deploy " + deployRef(offer)} />}
    />
  );
}

/* A pull request that is not in the queue, so there is nothing to open or to press. */
function FollowedRow({
  followed,
}: {
  followed: DeployFollowed;
  timeLabels: number;
}) {
  const now = deploysNow();
  const steps = stepsLine({ runs: followed.runs ?? [] }, now);
  const standing = followedStanding(followed, now);
  const notRead = notReadOfRow(followed, Date.now());
  return (
    <PlainRow
      name={deployTitle(followed)}
      line={
        <>
          <span class="row">
            <TimeLeft entry={followed} />
            {steps?.guess && (
              <span class="deploy-guess" aria-hidden="true">
                {steps.guess}
              </span>
            )}
            <span class="grouped-ref">{deployRef(followed)}</span>
          </span>
          {steps && <DeploySteps line={steps} />}
          {standing && <span class="grouped-line-words">{standing}</span>}
          {notRead && <span class="grouped-line-words">{notRead}</span>}
          <span class="deploy-followed-waiters">
            {followed.waiting.map((waiter) => (
              <span key={waiter.sid + waiter.for} class="row">
                <Waiter waiter={waiter} />
              </span>
            ))}
          </span>
        </>
      }
    />
  );
}

/* A request that the queue does not show yet, so there is nothing to open. */
function RequestRow({ request }: { request: DeployRequest }) {
  return (
    <PlainRow
      name={deployTitle(request)}
      line={
        <>
          <span class="row">
            <ChipOf chip={deployChip("requested")} />
            <span class="grouped-ref">{deployRef(request)}</span>
          </span>
          <FreeParagraph text={request.note} prefix="Your note: " />
        </>
      }
    />
  );
}

function Deployed({
  deployed,
  timeLabels,
}: {
  deployed: DeployEntry[];
  timeLabels: number;
}) {
  const open = DeploysStore.deployedOpen.value;
  const { shown, more } = deployedShown(
    deployed,
    DeploysStore.deployedWhole.value,
  );
  return (
    <FoldedEnd
      id="deploys-deployed"
      label="Deployed"
      number={deployed.length}
      fold={{
        id: "deploys-deployed-toggle",
        open,
        onToggle: (header) =>
          keepPlace(() => {
            DeploysStore.deployedOpen.value = !open;
          }, header),
      }}
    >
      <ListGroup
        id="deploys-deployed-rows"
        label="Deployed"
        allOf="deploys-deployed"
      >
        {shown.map((entry) => (
          <DeployedRow key={entry.id} entry={entry} timeLabels={timeLabels} />
        ))}
        {more > 0 && (
          <MoreRow
            words={"Show " + more + " more"}
            onPress={() => {
              DeploysStore.deployedWhole.value = true;
            }}
          />
        )}
      </ListGroup>
    </FoldedEnd>
  );
}

function DeployedRow({ entry }: { entry: DeployEntry; timeLabels: number }) {
  const ref = useRef<HTMLButtonElement>(null);
  useTrackedRow(ref, deployRowId(entry.id));
  const contradicted = disagreement(entry, deploysNow());
  return (
    <ListRow
      rowRef={ref}
      id={deployRowId(entry.id)}
      faint
      title={deployTitle(entry)}
      line={
        <span class="row">
          <DeployState entry={entry} />
          <span class="grouped-ref">{deployRef(entry)}</span>
          <Since iso={entry.finishedAt ?? null} />
        </span>
      }
      below={contradicted && <p class="deploy-github">{contradicted}</p>}
      onClick={() => openEntry(entry.id)}
    />
  );
}
