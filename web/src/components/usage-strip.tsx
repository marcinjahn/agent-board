/* The usage of the accounts and the load of the server's machine, above the panes that stand side by
   side. Each part follows only the store it shows, so that an answer draws nothing else again. */

import { createRef } from "preact";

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
  THREE_ACCOUNTS,
} from "../rules/usage-strip.ts";
import { displayedTitle, sessionOf } from "../sessions.ts";
import { machine } from "../stores/machine.ts";
import { usage } from "../stores/usage.ts";
import { AccountName, GraphLine, Said, WindowParts } from "./usage-parts.tsx";
import { useMedia } from "./use-media.ts";

const GRAPH = { width: 64, height: 20 };

const strip = createRef<HTMLButtonElement>();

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
          <Accounts timeLabels={timeLabels} />
          <Machine />
          <MostCpu />
        </>
      )}
    </button>
  );
}

/* Says its times anew whenever `timeLabels` is another. */
function Accounts(_: { timeLabels: number }) {
  const places = useMedia(THREE_ACCOUNTS) ? 3 : 2;
  const part = usagePart(usage.value, Date.now());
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
  const { shown, more } = shortForm(part.accounts, places);
  return (
    <>
      {shown.map((account, index) => (
        <Account key={index} account={account} />
      ))}
      {more > 0 && (
        <>
          <span class="usage-more" aria-hidden="true">
            +{more}
          </span>
          <Said words={moreAccountsSpoken(more)} />
        </>
      )}
    </>
  );
}

function Account({ account }: { account: AccountView }) {
  const { line, age, fiveHour, sevenDay } = account;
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
            <TimedWindow name="5 h" window={fiveHour} timed={!age} />
          )}
          {sevenDay && (
            <TimedWindow name="Week" window={sevenDay} timed={!age} />
          )}
          {age && <span class="usage-age">{age}</span>}
        </span>
      )}
    </>
  );
}

function TimedWindow({
  name,
  window,
  timed,
}: {
  name: string;
  window: WindowView;
  timed: boolean;
}) {
  return (
    <>
      <WindowParts name={name} window={window} />
      {timed && window.kind === "current" && window.timeLeft && (
        <span class="usage-left">{window.timeLeft.short}</span>
      )}
    </>
  );
}

function Machine() {
  const held = machine.value;
  const view = machineView(held);
  if (!view || isMachineMissing(held)) return null;
  const { width, height } = GRAPH;
  return (
    <>
      <MeterParts
        name="CPU"
        meter={view.cpu}
        graph={cpuGraph(held, width, height)}
      />
      <MeterParts
        name="Memory"
        meter={view.memory}
        graph={memoryGraph(held, width, height)}
      />
    </>
  );
}

function MeterParts({
  name,
  meter,
  graph,
}: {
  name: string;
  meter: Meter;
  graph: Graph | null;
}) {
  return (
    <>
      <Said words={meterSpoken(name, meter)} />
      <span class="usage-meter" aria-hidden="true">
        {name}
      </span>
      {meter.state !== "not_available" && (
        <GraphLine graph={graph} {...GRAPH} />
      )}
      <span class="usage-figure" aria-hidden="true">
        {meter.figure ?? meter.words}
      </span>
    </>
  );
}

function MostCpu() {
  const hasRoom = useMedia(MOST_CPU);
  if (!hasRoom) return null;
  const held = machine.value;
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
      <span class="usage-meter" aria-hidden="true">
        Most CPU
      </span>
      <span class="usage-top" aria-hidden="true">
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
