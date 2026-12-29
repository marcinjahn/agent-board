/* The fact "Agents" of a phase's sheet. It follows its store by itself. */

import { phaseAgentsText } from "../rules/phase-work.ts";
import * as StepWorkStore from "../stores/step-work.ts";

export function PhaseAgentsFact() {
  const agents = StepWorkStore.work.value?.agents;
  const text = agents && phaseAgentsText(agents);
  if (!text) return null;
  return (
    <div class="step-fact">
      <dt>Agents</dt>
      <dd>{text}</dd>
    </div>
  );
}
