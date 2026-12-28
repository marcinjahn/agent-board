/* What gives way in the top bar when its room is short. */

export type BarPart = "name" | "figure" | "state";

/* A part is cut only once those before it have no width left; one that is not named is never cut. */
export const CUT_ORDER: readonly BarPart[] = ["name", "figure"];
