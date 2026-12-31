/* The usage of the accounts and the load of the server's machine, above the panes that stand side by
   side. Each part follows only the store it shows, so that an answer draws nothing else again. */

import { computed } from "@preact/signals";
import { createRef } from "preact";
import type { RefObject } from "preact";
import { useRef } from "preact/hooks";

import { NOT_REACHED } from "../host-reached.ts";
import type { MachineReply } from "../payloads.ts";
import type { Answered } from "../rules/answered.ts";
import {
  cpuGraph,
  isMachineMissing,
  machineView,
  memoryGraph,
  sessionFigure,
  sessionsByUse,
} from "../rules/machine-meters.ts";
import type { Graph, Meter } from "../rules/machine-meters.ts";
import { shortForm, usagePart } from "../rules/usage-accounts.ts";
import type { AccountView, WindowView } from "../rules/usage-accounts.ts";
import {
  accountSpoken,
  meterSpoken,
  moreAccountsSpoken,
  MOST_CPU,
  saysNotReached,
  THREE_ACCOUNTS,
} from "../rules/usage-strip.ts";
import { displayedTitle, sessionOf } from "../sessions.ts";
import * as BoardStore from "../stores/board.ts";
import { machine } from "../stores/machine.ts";
import { isUsageFromBeforeAbsence, usage } from "../stores/usage.ts";
import { AccountName, GraphLine, Said, WindowParts } from "./usage-parts.tsx";
import { useMedia } from "./use-media.ts";

const GRAPH = { width: 64, height: 20 };

/** What was last told of the machine, for as long as the page stands. */
type LastTold = RefObject<Answered<MachineReply> | null>;

const strip = createRef<HTMLButtonElement>();

const isHostAway = computed(() =>
  saysNotReached(usage.value, machine.value, BoardStore.offline.value),
);

export function observeUsageStrip(observer: ResizeObserver): void {
  if (strip.current) observer.observe(strip.current);
}

export function usageStripHasFocus(): boolean {
  return !!strip.current && strip.current === document.activeElement;
}

export function UsageStrip({
  shown,
  timeLabels,
  onOpen,
}: {
  shown: boolean;
  timeLabels: number;
  onOpen: (opener: HTMLElement) => void;
}) {
  const lastTold: LastTold = useRef(null);
  return (
    <button
      ref={strip}
      type="button"
      class="usage-strip"
      id="usage-strip"
      hidden={!shown}
      onClick={(event) => onOpen(event.currentTarget)}
    >
      {shown && (
        <>
          <Said words="Usage" />
          <HostAway />
          <Accounts timeLabels={timeLabels} />
          <Machine last={lastTold} />
          <MostCpu last={lastTold} />
        </>
      )}
    </button>
  );
}

function HostAway() {
  return isHostAway.value ? (
    <span class="usage-words">{NOT_REACHED}</span>
  ) : null;
}

/* Says its times anew whenever `timeLabels` is another. */
function Accounts(_: { timeLabels: number }) {
  const places = useMedia(THREE_ACCOUNTS) ? 3 : 2;
  const part = usagePart(
    usage.value,
    Date.now(),
    isUsageFromBeforeAbsence.value,
  );
  if (part.kind === "nothing") return null;
  if (part.kind === "quiet")
    return (
      <>
        <span class="usage-words" aria-hidden="true">
          {part.words}
        </span>
        <Said words={part.words} />
      </>
    );
  const { shown, more, moreLevel } = shortForm(part.accounts, places);
  return (
    <>
      {shown.map((account, index) => (
        <Account key={index} account={account} />
      ))}
      {more > 0 && (
        <>
          <span
            class="usage-more"
            data-level={moreLevel ?? undefined}
            aria-hidden="true"
          >
            +{more}
          </span>
          <Said words={moreAccountsSpoken(more, moreLevel)} />
          <Rule />
        </>
      )}
    </>
  );
}

function Account({ account }: { account: AccountView }) {
  const { isOld, line, age, fiveHour, sevenDay } = account;
  /* A current reading with an age is from before an absence of the host: the age stands where the
     times left stood. */
  const times = !age ? "shown" : isOld ? "none" : "held";
  return (
    <>
      <Said words={accountSpoken(account)} />
      <AccountName account={account} />
      {line ? (
        <span class="usage-words" aria-hidden="true">
          {line}
        </span>
      ) : (
        <span class="usage-windows" aria-hidden="true">
          {fiveHour && (
            <TimedWindow name="5 h" window={fiveHour} times={times} />
          )}
          {sevenDay && (
            <TimedWindow name="Week" window={sevenDay} times={times} />
          )}
          {age && <span class="usage-age">{age}</span>}
        </span>
      )}
      <Rule />
    </>
  );
}

/* Ends an account and "+N", so that it stands between each of them and what follows. It is a part of
   the strip like any other, which leaves the parts of an account to give way as they do. */
function Rule() {
  return <span class="usage-rule" aria-hidden="true" />;
}

function TimedWindow({
  name,
  window,
  times,
}: {
  name: string;
  window: WindowView;
  times: "shown" | "held" | "none";
}) {
  return (
    <>
      <WindowParts name={name} window={window} />
      {times !== "none" && window.kind === "current" && window.timeLeft && (
        <span class={partClass("usage-left", times === "held")}>
          {window.timeLeft.short}
        </span>
      )}
    </>
  );
}

/* What is told of the machine now. While that is awaited again, what was told last: out of sight, it
   holds the room of its parts, which the accounts would else take. */
function machineToDraw(last: LastTold): {
  held: Answered<MachineReply>;
  isRoomOnly: boolean;
} {
  const held = machine.value;
  if (held.kind === "awaited" && last.current)
    return { held: last.current, isRoomOnly: true };
  last.current = held;
  return { held, isRoomOnly: false };
}

function Machine({ last }: { last: LastTold }) {
  const { held, isRoomOnly } = machineToDraw(last);
  const view = machineView(held);
  if (!view || isMachineMissing(held)) return null;
  const { width, height } = GRAPH;
  return (
    <>
      <MeterParts
        name="CPU"
        meter={view.cpu}
        graph={cpuGraph(held, width, height)}
        isRoomOnly={isRoomOnly}
      />
      <MeterParts
        name="Memory"
        meter={view.memory}
        graph={memoryGraph(held, width, height)}
        isRoomOnly={isRoomOnly}
      />
    </>
  );
}

function MeterParts({
  name,
  meter,
  graph,
  isRoomOnly,
}: {
  name: string;
  meter: Meter;
  graph: Graph | null;
  isRoomOnly: boolean;
}) {
  return (
    <>
      {!isRoomOnly && <Said words={meterSpoken(name, meter)} />}
      <span class={partClass("usage-meter", isRoomOnly)} aria-hidden="true">
        {name}
      </span>
      {meter.state !== "not_available" && (
        <GraphLine graph={isRoomOnly ? null : graph} {...GRAPH} />
      )}
      <span class={partClass("usage-figure", isRoomOnly)} aria-hidden="true">
        {meter.figure ?? meter.words}
      </span>
    </>
  );
}

const partClass = (name: string, isRoomOnly: boolean) =>
  isRoomOnly ? `${name} is-room-only` : name;

function MostCpu({ last }: { last: LastTold }) {
  const hasRoom = useMedia(MOST_CPU);
  const { held, isRoomOnly } = machineToDraw(last);
  if (!hasRoom) return null;
  const rows = (sessionsByUse(held)?.top ?? []).flatMap(({ sessionId }) => {
    const session = sessionOf(sessionId);
    if (!session) return [];
    return [
      {
        sessionId,
        title: displayedTitle(session),
        figure: sessionFigure(held, sessionId, false, "short"),
      },
    ];
  });
  if (rows.length === 0) return null;
  return (
    <>
      <span class={partClass("usage-meter", isRoomOnly)} aria-hidden="true">
        Most CPU
      </span>
      <span class={partClass("usage-top", isRoomOnly)} aria-hidden="true">
        {rows.map(({ sessionId, title, figure }) => (
          <span key={sessionId} class="usage-top-row">
            <span class="usage-top-title">{title}</span>
            <span class="usage-percent">{figure}</span>
          </span>
        ))}
      </span>
    </>
  );
}
