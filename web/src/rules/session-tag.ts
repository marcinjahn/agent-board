/* The session tag: one of five words the user gives a session, or none. */

export const SESSION_TAGS = ["sky", "teal", "lime", "pink", "purple"] as const;

export type SessionTag = (typeof SESSION_TAGS)[number];

/* A board can hold a word that this page does not know, and the page then shows no tag. */
export function sessionTag(value: unknown): SessionTag | null {
  return SESSION_TAGS.find((tag) => tag === value) ?? null;
}

export function tagName(tag: SessionTag | null): string {
  return tag === null ? "None" : tag[0]?.toUpperCase() + tag.slice(1);
}

export function taggedWords(tag: SessionTag): string {
  return `tagged ${tag}`;
}

/* What the words of a session's row and button end with. */
export function taggedEnding(tag: SessionTag | null | undefined): string {
  return tag ? `, ${taggedWords(tag)}` : "";
}

/* As taggedEnding(), and stands after it. */
export function silencedEnding(silenced: boolean | undefined): string {
  return silenced ? ", silenced" : "";
}
