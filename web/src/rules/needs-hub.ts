const NEEDS: Record<string, string> = {
  ready_to_merge: "ready to merge",
  gate: "a gate waits",
  failed: "a run failed",
};

/* What a deployment needs a hub for, as its entry and its notification say it; "" where that is
   not said, or is a word of a newer server. */
export function needsHubWords(needs: string | undefined): string {
  return needs && Object.hasOwn(NEEDS, needs)
    ? "Needs a hub: " + NEEDS[needs]
    : "";
}
