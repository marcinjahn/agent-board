/* The usage of the first account and the load of the server's machine, at the head of the page that
   holds the sessions list. Each row follows only the store it shows. */

import { createRef } from "preact";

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
} from "../rules/usage-strip.ts";
import { machine } from "../stores/machine.ts";
import { usage } from "../stores/usage.ts";
import { Icon } from "./marks.tsx";
import { AccountName, GraphLine, Said, WindowParts } from "./usage-parts.tsx";

const GRAPH = { width: 44, height: 16 };

const line = createRef<HTMLButtonElement>();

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
        <FirstAccount timeLabels={timeLabels} />
        <Machine />
      </span>
      <Icon name="chevron" />
    </button>
  );
}

/* Holds its row while the answer is awaited. Says its times anew whenever `timeLabels` is
   another. */
function FirstAccount(_: { timeLabels: number }) {
  const held = usage.value;
  if (isUsageMissing(held)) return null;
  const part = usagePart(held, Date.now());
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
        <Account key={account.label} account={account} />
      ))}
      <Rest ago={shown[0]?.ago ?? null} more={more} />
    </span>
  );
}

/* The end of the row. An old reading's age takes the place of the count of the other accounts; it
   is already spoken with the account. */
function Rest({ ago, more }: { ago: string | null; more: number }) {
  const seen = ago ?? (more > 0 ? `+${more} more` : null);
  return (
    <>
      {seen && (
        <span class="usage-rest" aria-hidden="true">
          {seen}
        </span>
      )}
      {more > 0 && <Said words={moreAccountsSpoken(more)} />}
    </>
  );
}

function Account({ account }: { account: AccountView }) {
  const { line, fiveHour, sevenDay } = account;
  return (
    <>
      <Said words={accountSpoken(account)} />
      <AccountName account={account} />
      {line && (
        <span class="usage-words" aria-hidden="true">
          {line}
        </span>
      )}
      {fiveHour && <Window name="5 h" window={fiveHour} />}
      {sevenDay && <Window name="Week" window={sevenDay} />}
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
  );
}
