/* The deploys in place of a session: the hub, then the queue in its sections. They follow the queue on
   their own. */

import { useRef } from "preact/hooks";

import { queueShown } from "../deploy-form.ts";
import { acceptHub, startHub } from "../deploys-presses.ts";
import { openEntry } from "../opened-deploy.ts";
import type { DeployEntry, DeployHub, DeployOffer } from "../payloads.ts";
import { keepPlace } from "../place.ts";
import {
  deployChip,
  deployedShown,
  deployRef,
  deployTitle,
  hubLine,
  sectionsOf,
} from "../rules/deploys.ts";
import type { DeployRequest, QueueShown } from "../rules/deploys.ts";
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
  RunState,
  SessionButton,
} from "./deploy-parts.tsx";
import {
  FoldedEnd,
  ListGroup,
  ListRow,
  MoreRow,
  PlainRow,
} from "./grouped-list.tsx";
import { NoticeBox } from "./marks.tsx";
import {
  FreeParagraph,
  PullRequestChips,
  RefusalLine,
  Since,
} from "./row-parts.tsx";
import { useTrackedRow } from "./tracked-row.ts";

/* `timeLabels` is another number when it is to say anew how long ago something was. */
export function DeploysPlace(_: { timeLabels: number }) {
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
      {/* The page itself says that its server does not answer. */}
      {failed && !BoardStore.offline.value && (
        <NoticeBox tone="bad" id="deploys-failed">
          The deploys could not be read: {failed}
        </NoticeBox>
      )}
      {queue ? (
        <Queue {...queue} />
      ) : (
        !failed && <p class="empty">Reading the deploys…</p>
      )}
    </main>
  );
}

function Hub({ hub }: { hub: DeployHub }) {
  const { words, session, press, trouble } = hubLine(hub, Date.now());
  const busy = !!DeploysStore.pressing.value[DeploysStore.HUB];
  const { sid } = hub;
  return (
    <>
      <div class="state-line" id="deploys-hub">
        <span class={trouble ? "head-trouble bad" : undefined}>{words}</span>
        {session && <SessionButton {...session} />}
        {press === "start" && (
          <button
            type="button"
            class="btn small"
            id="deploys-start-hub"
            disabled={busy}
            onClick={startHub}
          >
            Start a hub
          </button>
        )}
        {press === "accept" && sid && (
          <button
            type="button"
            class="btn primary small"
            id="deploys-accept-hub"
            disabled={busy}
            onClick={() => acceptHub(sid)}
          >
            Accept
          </button>
        )}
      </div>
      <RefusalLine
        text={DeploysStore.refusals.value[DeploysStore.HUB] ?? null}
      />
    </>
  );
}

function Queue({ entries, offers, requested }: QueueShown) {
  const { waiting, underWay, deployed } = sectionsOf({ entries });
  if (!entries.length && !offers.length && !requested.length)
    return (
      <div class="deploys-queue">
        <p class="empty items-empty">Nothing is queued</p>
      </div>
    );
  return (
    <div class="deploys-queue">
      {waiting.length + offers.length > 0 && (
        <ListGroup id="deploys-waiting" label="Waiting for you">
          {waiting.map((entry) => (
            <EntryRow key={entry.id} entry={entry} strong />
          ))}
          {offers.map((offer) => (
            <OfferRow key={offer.url} offer={offer} />
          ))}
        </ListGroup>
      )}
      {underWay.length + requested.length > 0 && (
        <ListGroup id="deploys-under-way" label="Under way">
          {underWay.map((entry, index) => (
            <EntryRow key={entry.id} entry={entry} number={index + 1} />
          ))}
          {requested.map((request) => (
            <RequestRow key={request.url} request={request} />
          ))}
        </ListGroup>
      )}
      {deployed.length > 0 && <Deployed deployed={deployed} />}
    </div>
  );
}

function EntryRow({
  entry,
  number,
  strong,
}: {
  entry: DeployEntry;
  number?: number;
  strong?: boolean;
}) {
  const { hold, note, hubNote, question, requestedBy, waits } = entry;
  const run = entry.runs.at(-1);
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
        <span class="row">
          <DeployState entry={entry} />
          <span class="grouped-ref">{deployRef(entry)}</span>
          {run?.stage && <span>{run.stage}</span>}
          {run && <RunState run={run} />}
        </span>
      }
      chevron
      below={
        (said || byHub || hasPresses(entry)) && (
          <>
            <DeployWords entry={entry} />
            {byHub && <p class="hint">Added in the hub's terminal</p>}
            {hasPresses(entry) && <EntryPresses entry={entry} />}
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
            {item && (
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

function Deployed({ deployed }: { deployed: DeployEntry[] }) {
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
          <DeployedRow key={entry.id} entry={entry} />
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

function DeployedRow({ entry }: { entry: DeployEntry }) {
  const ref = useRef<HTMLButtonElement>(null);
  useTrackedRow(ref, deployRowId(entry.id));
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
      onClick={() => openEntry(entry.id)}
    />
  );
}
