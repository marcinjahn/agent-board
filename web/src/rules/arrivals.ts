/* What of a drawing is new to the reader, told from what was drawn before it. */

/* A row, a heading with its group, or a notice. */
export type Block = {
  key: string;
  area: string;
  /** The key of the group that holds it; null outside one. */
  group: string | null;
};

/* A state mark or a count. */
export type Sign = {
  key: string;
  area: string;
  /** The key of the row or other element it belongs to. */
  owner: string;
  value: string;
  /** The number of a count; null for a mark. */
  counted: number | null;
};

export type Drawing = {
  /* By the key of each part of the page on screen, the circumstances it was drawn in: what the
     reader chose to see there. */
  areas: ReadonlyMap<string, string>;
  blocks: readonly Block[];
  signs: readonly Sign[];
};

export type News = {
  /** The areas the reader had before them as they are now, in which alone anything is new. */
  known: ReadonlySet<string>;
  /** The blocks that came, and those that came to another group. */
  arrived: ReadonlyMap<string, "new" | "moved">;
  /** The signs that show another value. */
  changed: ReadonlySet<string>;
  /** The counts that grew, which are not among `changed`. */
  grew: ReadonlySet<string>;
};

function byKey<One extends { key: string }>(ones: readonly One[]) {
  return new Map(ones.map((one) => [one.key, one]));
}

export function newsOf(before: Drawing, after: Drawing): News {
  const known = new Set(
    [...after.areas]
      .filter(([area, scope]) => before.areas.get(area) === scope)
      .map(([area]) => area),
  );

  const blocksBefore = byKey(before.blocks);
  const arrived = new Map<string, "new" | "moved">();
  for (const { key, area, group } of after.blocks) {
    if (!known.has(area)) continue;
    const old = blocksBefore.get(key);
    if (!old) arrived.set(key, "new");
    else if (old.group !== group) arrived.set(key, "moved");
  }

  const signsBefore = byKey(before.signs);
  const changed = new Set<string>();
  const grew = new Set<string>();
  for (const { key, area, owner, value, counted } of after.signs) {
    /* What has just come shows its signs as part of itself. */
    if (!known.has(area) || arrived.get(owner) === "new") continue;
    const old = signsBefore.get(key);
    if (!old) {
      if (counted !== null) grew.add(key);
    } else if (old.value !== value) {
      const larger =
        counted !== null && old.counted !== null && counted > old.counted;
      (larger ? grew : changed).add(key);
    }
  }

  return { known, arrived, changed, grew };
}
