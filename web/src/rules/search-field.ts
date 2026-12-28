/* When the search field heads the items. The key of the search brings it under the same terms. */

export type SearchFacts = {
  /** How many items the session has, open or not, the mirrored ones included, whatever is searched
      for. */
  items: number;
  /** A view among the items has rows that a search could find. */
  views: boolean;
  /** What the field holds. */
  text: string;
  /** The field has the focus, or is about to be given it. */
  focused: boolean;
};

export function hasSearchField(facts: SearchFacts): boolean {
  return facts.items > 0 || facts.views || facts.text !== "" || facts.focused;
}
