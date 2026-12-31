/* The usage of the first account and the load of the server's machine, at the head of the page that
   holds the sessions list. Each row follows only the store it shows. */

import { computed } from "@preact/signals";
import { createRef } from "preact";

import { NOT_REACHED } from "../host-reached.ts";
import { drawnWithoutHost } from "../kept-clock.ts";
import {
  cpuGraph,
  isMachineMissing,
  machineView,
} from "../rules/machine-meters.ts";
import {
  isUsageMissing,
  shortForm,
  usagePart,
} from "../rules/usage-accounts.ts";
import type { AccountView, WindowView } from "../rules/usage-accounts.ts";
import {
  accountSpoken,
  meterSpoken,
  moreAccountsSpoken,
  saysNotReached,
} from "../rules/usage-strip.ts";
import * as BoardStore from "../stores/board.ts";
import { machine } from "../stores/machine.ts";
import { usage } from "../stores/usage.ts";
import { Icon } from "./marks.tsx";
import { GraphLine, Said, WindowParts } from "./usage-parts.tsx";

const GRAPH = { width: 44, height: 16 };

const line = createRef<HTMLButtonElement>();

const isHostAway = computed(() =>
  saysNotReached(usage.value, machine.value, BoardStore.offline.value),
);

export function usageLineHasFocus(): boolean {
  return !!line.current && line.current === document.activeElement;
}

export function UsageLine({
  timeLabels,
  onOpen,
}: {
  timeLabels: number;
  onOpen: (opener: HTMLElement) => void;
}) {
  return (
    <button
      ref={line}
      type="button"
      class="usage-line"
      id="usage-line"
      onClick={(event) => onOpen(event.currentTarget)}
    >
      <Said words="Usage" />
      <span class="usage-rows">
        <Rows timeLabels={timeLabels} />
      </span>
      <Icon name="chevron" />
    </button>
  );
}

function Rows({ timeLabels }: { timeLabels: number }) {
  if (isHostAway.value)
    return (
      <span class="usage-row">
        <span class="usage-words">{NOT_REACHED}</span>
      </span>
    );
  return (
    <>
      <FirstAccount timeLabels={timeLabels} />
      <Machine />
    </>
  );
}

/* Holds its row while the answer is awaited. Says its times anew whenever `timeLabels` is
   another. */
function FirstAccount(_: { timeLabels: number }) {
  const held = usage.value;
  if (isUsageMissing(held)) return null;
  const part = usagePart(held, Date.now(), drawnWithoutHost());
  if (part.kind === "nothing") return <span class="usage-row" />;
  if (part.kind === "quiet")
    return (
      <span class="usage-row">
        <span class="usage-words" aria-hidden="true">
          {part.words}
        </span>
        <Said words={part.words} />
      </span>
    );
  const { shown, more } = shortForm(part.accounts, 1);
  return (
    <span class="usage-row">
      {shown.map((account) => (
        <Account key={account.label} account={account} more={more} />
      ))}
    </span>
  );
}

/* The end of the row. An old reading's age takes the place of the count of the other accounts; it
   is already spoken with the account. The word of the count stands apart, for a narrow row to leave
   it out. */
function Rest({ ago, more }: { ago: string | null; more: number }) {
  return (
    <>
      {(ago || more > 0) && (
        <span class="usage-rest" aria-hidden="true">
          {ago ?? (
            <>
              <span>+{more}</span> <span class="usage-rest-word">more</span>
            </>
          )}
        </span>
      )}
      {more > 0 && <Said words={moreAccountsSpoken(more)} />}
    </>
  );
}

/* Not `AccountName`, whose two boxes would be two cells of the row: here the name is a cell of its
   own, and its mark stands with what follows it. */
function Account({ account, more }: { account: AccountView; more: number }) {
  const { label, activity, line, fiveHour, sevenDay, ago } = account;
  return (
    <>
      <Said words={accountSpoken(account)} />
      <span class="usage-name" aria-hidden="true">
        {label}
      </span>
      <span class="usage-values">
        {activity?.state === "active" && (
          <span class="usage-active" aria-hidden="true">
            <span class="usage-dot" />
            <span>active</span>
          </span>
        )}
        {line && (
          <span class="usage-words" aria-hidden="true">
            {line}
          </span>
        )}
        {fiveHour && <Window name="5 h" window={fiveHour} />}
        {sevenDay && <Window name="Week" window={sevenDay} />}
        <Rest ago={ago} more={more} />
      </span>
    </>
  );
}

function Window({ name, window }: { name: string; window: WindowView }) {
  return (
    <span class="usage-window" aria-hidden="true">
      <WindowParts name={name} window={window} />
    </span>
  );
}

function Machine() {
  const held = machine.value;
  if (isMachineMissing(held)) return null;
  const view = machineView(held);
  if (!view) return <span class="usage-row" />;
  const { cpu, memory } = view;
  return (
    <span class="usage-row">
      <Said words={meterSpoken("CPU", cpu)} />
      <Said words={meterSpoken("Memory", memory)} />
      <span class="usage-name usage-host" aria-hidden="true">
        This PC
      </span>
      <span class="usage-values">
        <span class="usage-window" aria-hidden="true">
          <span class="usage-label">CPU</span>
          {cpu.state !== "not_available" && (
            <GraphLine
              graph={cpuGraph(held, GRAPH.width, GRAPH.height)}
              {...GRAPH}
            />
          )}
          <span class="usage-figure">{cpu.percent ?? cpu.words}</span>
        </span>
        <span class="usage-window" aria-hidden="true">
          <span class="usage-label">Memory</span>
          <span class="usage-figure">{memory.percent ?? memory.words}</span>
        </span>
      </span>
    </span>
  );
}
