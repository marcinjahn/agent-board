/* All that is told of the usage of the accounts and of the load of the server's machine, in the view
   that the usage strip and the usage line open. Each part follows only the stores it shows. */

import {
  isMachineMissing,
  machinePlots,
  sessionsByUse,
} from "../rules/machine-meters.ts";
import type { OtherRow, Plot, UseRow } from "../rules/machine-meters.ts";
import {
  isUsageMissing,
  leftOutWords,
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
import { usage } from "../stores/usage.ts";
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
      <Accounts part={usagePart(held, Date.now())} />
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
  const { label, activity, line, age, fiveHour, sevenDay } = account;
  return (
    <div class="usage-account">
      <div class="usage-account-head">
        <h4>{label}</h4>
        {activity && (
          <span class="usage-activity">
            {activity.state === "active" && <span class="usage-dot" />}
            {activity.words}
          </span>
        )}
        {age && <span class="usage-age">{age}</span>}
      </div>
      {line && <p class="usage-quiet">{line}</p>}
      {fiveHour && <Window name="5 hours" window={fiveHour} timed={!age} />}
      {sevenDay && <Window name="Week" window={sevenDay} timed={!age} />}
    </div>
  );
}

function Window({
  name,
  window,
  timed,
}: {
  name: string;
  window: WindowView;
  timed: boolean;
}) {
  return (
    <div class="usage-limit">
      <WindowParts name={name} window={window} />
      {timed && window.kind === "current" && window.timeLeft && (
        <span class="usage-left">{window.timeLeft.long}</span>
      )}
    </div>
  );
}

function ThisPc() {
  const plots = machinePlots(machine.value, PLOT.width, PLOT.height);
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

function Sessions() {
  const held = machine.value;
  if (isMachineMissing(held)) return null;
  const use = sessionsByUse(held);
  return (
    <section class="usage-section">
      <h3>Sessions by use</h3>
      {use?.words && <p class="usage-quiet">{use.words}</p>}
      {use && !use.words && (
        <ul class="usage-uses">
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
      )}
    </section>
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
              style={{ width: cpuShare * 100 + "%" }}
            />
          )}
        </span>
        <span class="usage-percent">{cpu}</span>
      </span>
      <span class="usage-use-memory">{memory}</span>
    </>
  );
}
