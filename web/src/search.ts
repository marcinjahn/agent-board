/* What the search field finds. */

import * as ItemRules from "./rules/item-rules.ts";
import * as SelectionStore from "./stores/selection.ts";

export function searchTerms(): string[] {
  return SelectionStore.query.value.toLowerCase().split(/\s+/).filter(Boolean);
}

export function searching(): boolean {
  return searchTerms().length > 0;
}

/* Whether every term of the search is in `text`, which is in lower case. */
export function found(text: string): boolean {
  return ItemRules.found(text, searchTerms());
}

export function matches(item: unknown): boolean {
  return found(ItemRules.searchText(item));
}
