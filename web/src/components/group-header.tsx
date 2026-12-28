/* The header of a group inside a section: its label, how many it holds and, where the group folds,
   the chevron. */

import { Icon, NumberBox } from "./marks.tsx";

type Fold = { id: string; open: boolean; onToggle: (header: Element) => void };

type GroupHeaderProps = {
  label: string;
  count: number;
  fold?: Fold;
};

export function GroupHeader({ label, count, fold }: GroupHeaderProps) {
  const content = (
    <>
      <span class="group-label">{label}</span> <NumberBox count={count} />
      <span class="group-line" />
    </>
  );
  if (!fold) return <div class="group-head">{content}</div>;
  return (
    <button
      class="group-head"
      type="button"
      id={fold.id}
      aria-expanded={fold.open}
      onClick={(event) => fold.onToggle(event.currentTarget)}
    >
      {content}
      <Icon name="fold" />
    </button>
  );
}
