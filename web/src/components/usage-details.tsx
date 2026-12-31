/* All that is told of the usage of the accounts and of the load of the server's machine, in the view
   that the usage strip and the usage line open. Each part follows only the stores it shows. */

import { useRef } from "preact/hooks";

import { hostReached, whyNotReached } from "../host-reached.ts";
import {
  isMachineMissing,
  machinePlots,
  sessionsByUse,
} from "../rules/machine-meters.ts";
import type {
  OtherRow,
  Plot,
  SessionsByUse,
  UseRow,
} from "../rules/machine-meters.ts";
import {
  isUsageMissing,
  leftOutWords,
  LEVEL_WORDS,
  usageFoot,
  usagePart,
} from "../rules/usage-accounts.ts";
import type {
  AccountView,
  UsagePart,
  WindowView,
} from "../rules/usage-accounts.ts";
import { displayedTitle, sessionOf } from "../sessions.ts";
import { machine } from "../stores/machine.ts";
import { isUsageFromBeforeAbsence, usage } from "../stores/usage.ts";
import { GraphLine, Said, WindowParts } from "./usage-parts.tsx";

/* The drawing is stretched to the width of the view; the height is the plot's own. */
const PLOT = { width: 640, height: 84 };

/* Says its times anew whenever `timeLabels` is another. */
export function UsageDetails({ timeLabels }: { timeLabels: number }) {
  return (
    <>
      <Subscriptions timeLabels={timeLabels} />
      <ThisPc />
      <Sessions />
    </>
  );
}

export function UsageDetailsFoot(_: { timeLabels: number }) {
  const foot = usageFoot(usage.value, Date.now());
  if (!foot) return null;
  return (
    <>
      {foot.read && <p class="usage-note">{foot.read}</p>}
      {foot.active && <p class="usage-note">{foot.active}</p>}
    </>
  );
}

function Subscriptions(_: { timeLabels: number }) {
  const held = usage.value;
  if (isUsageMissing(held)) return null;
  return (
    <section class="usage-section">
      <h3>Subscriptions</h3>
      <Accounts
        part={usagePart(held, Date.now(), isUsageFromBeforeAbsence.value)}
      />
    </section>
  );
}

function Accounts({ part }: { part: UsagePart }) {
  if (part.kind === "nothing") return null;
  if (part.kind === "quiet")
    return (
      <p class="usage-quiet">
        {part.words}
        {part.reason && ` · ${part.reason}`}
      </p>
    );
  const leftOut = leftOutWords(part.leftOut);
  return (
    <>
      {part.accounts.map((account) => (
        <Account key={account.label} account={account} />
      ))}
      {leftOut && <p class="usage-note">{leftOut}</p>}
    </>
  );
}

function Account({ account }: { account: AccountView }) {
  const { label, isOld, activity, line, age, fiveHour, sevenDay, level } =
    account;
  /* A current reading tells its age only where it is from before an absence of the host. It then
     stands where the first time left stood, for the head to take no further line and nothing below to
     move. */
  const rowOfAge = age && !isOld ? (fiveHour ?? sevenDay) : null;
  return (
    <div class="usage-account">
      <div class="usage-account-head">
        <h4 data-level={level ?? undefined}>{label}</h4>
        {activity && (
          <span class="usage-activity">
            {activity.state === "active" && <span class="usage-dot" />}
            {activity.words}
          </span>
        )}
        {age && !rowOfAge && <span class="usage-age">{age}</span>}
      </div>
      {line && <p class="usage-quiet">{line}</p>}
      {fiveHour && (
        <Window
          name="5 hours"
          window={fiveHour}
          timed={!age}
          age={rowOfAge === fiveHour ? age : null}
        />
      )}
      {sevenDay && (
        <Window
          name="Week"
          window={sevenDay}
          timed={!age}
          age={rowOfAge === sevenDay ? age : null}
        />
      )}
    </div>
  );
}

function Window({
  name,
  window,
  timed,
  age,
}: {
  name: string;
  window: WindowView;
  timed: boolean;
  age: string | null;
}) {
  return (
    <div class="usage-limit">
      <WindowParts name={name} window={window} />
      {window.kind === "current" && window.level && (
        <span class="visually-hidden">{LEVEL_WORDS[window.level]}</span>
      )}
      {timed && window.kind === "current" && window.timeLeft && (
        <span class="usage-left">{window.timeLeft.long}</span>
      )}
      {age && <span class="usage-age">{age}</span>}
    </div>
  );
}

/* Why nothing of the machine can be told now, or null while its answer is only to come. */
function whyNoMachine(): string | null {
  return hostReached() ? null : whyNotReached();
}

function ThisPc() {
  const plots = machinePlots(
    machine.value,
    whyNoMachine(),
    PLOT.width,
    PLOT.height,
  );
  if (!plots) return null;
  return (
    <section class="usage-section">
      <h3>This PC, the last 5 minutes</h3>
      <MeterPlot name="CPU" plot={plots.cpu} />
      <MeterPlot name="Memory" plot={plots.memory} />
    </section>
  );
}

function MeterPlot({ name, plot }: { name: string; plot: Plot }) {
  const { fact, now, scale, graph, words, spoken } = plot;
  return (
    <div class="usage-plot">
      <Said words={spoken} />
      <div class="usage-plot-head" aria-hidden="true">
        <h4>{name}</h4>
        {fact && <span class="usage-fact">{fact}</span>}
        {now && (
          <span class="usage-now">
            <strong>{now}</strong> now
          </span>
        )}
      </div>
      <div class="usage-scales" aria-hidden="true">
        {scale && (
          <>
            <span class="usage-scale">{scale.top}</span>
            <span class="usage-scale at-half">{scale.half}</span>
          </>
        )}
      </div>
      <div class="usage-plot-box" aria-hidden="true">
        <GraphLine graph={graph} {...PLOT} filled />
        {words && <span class="usage-plot-words">{words}</span>}
      </div>
      <div class="usage-plot-times" aria-hidden="true">
        <span>5 min ago</span>
        <span>{graph?.kind === "drawn" && `highest ${graph.highest}`}</span>
        <span>now</span>
      </div>
    </div>
  );
}

/* While the machine's answer is awaited again, the list that was told last holds its room out of sight:
   a view that grew shorter would lose the reader's place. */
function Sessions() {
  const lastTold = useRef<SessionsByUse | null>(null);
  const held = machine.value;
  if (isMachineMissing(held)) return null;
  const told = sessionsByUse(held);
  if (told) lastTold.current = told;
  const words = told ? told.words : whyNoMachine();
  const list = lastTold.current;
  return (
    <section class="usage-section">
      <h3>Sessions by use</h3>
      <div class="usage-uses-place">
        {words && <p class="usage-quiet">{words}</p>}
        {list && !list.words && <UseList use={list} isRoomOnly={!told} />}
      </div>
    </section>
  );
}

function UseList({
  use,
  isRoomOnly,
}: {
  use: SessionsByUse;
  isRoomOnly: boolean;
}) {
  return (
    <ul class={isRoomOnly ? "usage-uses is-room-only" : "usage-uses"}>
      <li class="usage-use usage-use-head">
        <span>Session</span>
        <span>CPU</span>
        <span class="usage-use-memory">Memory</span>
      </li>
      {use.rows.map((row) => (
        <SessionRow key={row.sessionId} row={row} />
      ))}
      {use.other && <Other row={use.other} />}
    </ul>
  );
}

function SessionRow({ row }: { row: UseRow }) {
  const session = sessionOf(row.sessionId);
  if (!session) return null;
  return (
    <li class="usage-use">
      <span class="usage-use-title">{displayedTitle(session)}</span>
      {row.words ? (
        <span class="usage-use-words">{row.words}</span>
      ) : (
        <Figures {...row} />
      )}
    </li>
  );
}

function Other({ row }: { row: OtherRow }) {
  return (
    <li class="usage-use usage-use-other">
      <span class="usage-use-title">{row.label}</span>
      <Figures {...row} />
    </li>
  );
}

function Figures({
  cpu,
  cpuShare,
  memory,
}: Pick<UseRow, "cpu" | "cpuShare" | "memory">) {
  return (
    <>
      <span class="usage-use-cpu">
        <span class="usage-bar">
          {cpuShare !== null && (
            <span
              class="usage-amount"
              style={{ "--share": String(cpuShare) }}
            />
          )}
        </span>
        <span class="usage-percent">{cpu}</span>
      </span>
      <span class="usage-use-memory">{memory}</span>
    </>
  );
}
