/* The rule of what the board's warnings say in one line. */

/* `more` stands apart from `first`, so that cutting a long first warning never takes it away. Null
   where there is nothing to say. */
export function foldedLine(
  warnings: readonly string[],
): { first: string; more: string } | null {
  const [first, ...rest] = warnings;
  if (first === undefined) return null;
  return { first, more: rest.length ? "and " + rest.length + " more" : "" };
}
