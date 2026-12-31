/* The usage of the first account and the load of the server's machine, at the head of the page that
   holds the sessions list. Each row follows only the store it shows. */

import { computed } from "@preact/signals";
import { createRef } from "preact";

import { NOT_REACHED } from "../host-reached.ts";
import {
  cpuGraph,
  isMachineMissing,
  machineView,
} from "../rules/machine-meters.ts";
import {
  isUsageMissing,
  shortForm,
  usagePart,
  usageReadWords,
} from "../rules/usage-accounts.ts";
import type {
  AccountView,
  UseLevel,
  WindowView,
} from "../rules/usage-accounts.ts";
import {
  accountSpoken,
  meterSpoken,
  moreAccountsSpoken,
  saysNotReached,
} from "../rules/usage-strip.ts";
import * as BoardStore from "../stores/board.ts";
import { machine } from "../stores/machine.ts";
import { isUsageFromBeforeAbsence, usage } from "../stores/usage.ts";
import { Icon } from "./marks.tsx";
import { GraphLine, Said, WindowParts } from "./usage-parts.tsx";

const GRAPH = { width: 44, height: 16 };

const line = createRef<HTMLButtonElement>();

const isHostAway = computed(() =>
  saysNotReached(usage.value, machine.value, BoardStore.offline.value),
);

/* The row of the machine stands and has nothing to tell of it, as while the host is away. */
const isMachineRowFree = computed(
  () => !isMachineMissing(machine.value) && !machineView(machine.value),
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
      <Machine timeLabels={timeLabels} />
    </>
  );
}

const usageNow = () =>
  usagePart(usage.value, Date.now(), isUsageFromBeforeAbsence.value);

/* The age of a current reading that is from before an absence of the host, which the free row of the
   machine tells, for the count of the other accounts to stay. */
function agoForMachineRow({ isOld, ago }: AccountView): string | null {
  return isMachineRowFree.value && !isOld ? ago : null;
}

/* Holds its row while the answer is awaited. Says its times anew whenever `timeLabels` is
   another. */
function FirstAccount(_: { timeLabels: number }) {
  if (isUsageMissing(usage.value)) return null;
  const part = usageNow();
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
  const { shown, more, moreLevel } = shortForm(part.accounts, 1);
  return (
    <span class="usage-row">
      {shown.map((account) => (
        <Account
          key={account.label}
          account={account}
          ago={agoForMachineRow(account) ? null : account.ago}
          more={more}
          moreLevel={moreLevel}
        />
      ))}
    </span>
  );
}

/* The end of the row. An old reading's age takes the place of the count of the other accounts; it
   is already spoken with the account. The word of the count stands apart, for a narrow row to leave
   it out. The count is marked, not the age, which is that of the account shown. */
function Rest({
  ago,
  more,
  moreLevel,
}: {
  ago: string | null;
  more: number;
  moreLevel: UseLevel | null;
}) {
  return (
    <>
      {(ago || more > 0) && (
        <span
          class="usage-rest"
          data-level={ago === null ? (moreLevel ?? undefined) : undefined}
          aria-hidden="true"
        >
          {ago ?? (
            <>
              <span>+{more}</span> <span class="usage-rest-word">more</span>
            </>
          )}
        </span>
      )}
      {more > 0 && <Said words={moreAccountsSpoken(more, moreLevel)} />}
    </>
  );
}

/* Not `AccountName`, whose two boxes would be two cells of the row: here the name is a cell of its
   own, and its mark stands with what follows it. */
function Account({
  account,
  ago,
  more,
  moreLevel,
}: {
  account: AccountView;
  ago: string | null;
  more: number;
  moreLevel: UseLevel | null;
}) {
  const { label, activity, line, fiveHour, sevenDay, level } = account;
  return (
    <>
      <Said words={accountSpoken(account)} />
      <span
        class="usage-name"
        data-level={level ?? undefined}
        aria-hidden="true"
      >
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
        <Rest ago={ago} more={more} moreLevel={moreLevel} />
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

/* Already spoken with the account. Says its time anew whenever `timeLabels` is another. */
function UsageRead(_: { timeLabels: number }) {
  const part = usageNow();
  if (part.kind !== "accounts") return null;
  const ago = agoForMachineRow(part.accounts[0]!);
  return ago ? (
    <span class="usage-age" aria-hidden="true">
      {usageReadWords(ago)}
    </span>
  ) : null;
}

function Machine({ timeLabels }: { timeLabels: number }) {
  const held = machine.value;
  if (isMachineMissing(held)) return null;
  const view = machineView(held);
  if (!view)
    return (
      <span class="usage-row">
        <UsageRead timeLabels={timeLabels} />
      </span>
    );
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
