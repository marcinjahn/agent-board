/* What is read anew at each redraw takes over from what was read before it: a part that says the same
   stays the same object. So identity tells whether a part changed, at any depth, without a look at
   what is in it. The parts of a part are taken over first, then the part itself. */

type Same<Part> = (before: Part, next: Part) => boolean;

/* Whether two records or lists hold the same values, each compared by identity. */
export function sameFields(before: object, next: object): boolean {
  if (before === next) return true;
  const was: [string, unknown][] = Object.entries(before);
  const now = new Map<string, unknown>(Object.entries(next));
  return (
    was.length === now.size &&
    was.every(([name, value]) => now.has(name) && now.get(name) === value)
  );
}

export function takeOver<Part extends object>(
  before: Part | null | undefined,
  next: Part,
  same: Same<Part> = sameFields,
): Part {
  return before && same(before, next) ? before : next;
}

/* `next` with each part of `before` that has the same key and says the same. */
export function takeOverList<Part extends { key: string }>(
  before: Part[],
  next: Part[],
  same: Same<Part> = sameFields,
): Part[] {
  const known = new Map(before.map((part) => [part.key, part]));
  return takeOver(
    before,
    next.map((part) => takeOver(known.get(part.key), part, same)),
  );
}
