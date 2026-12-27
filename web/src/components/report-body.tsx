/* The text of a report, drawn from its blocks. Whatever the text holds becomes an element or a text
   of this module, and none of them loads anything. */

import type { ComponentChildren } from "preact";
import { useMemo } from "preact/hooks";

import { reportBlocks } from "../rules/report-text.ts";
import type { Block, Inline, ListItem } from "../rules/report-text.ts";
import { OutsideLink } from "./row-parts.tsx";

/* `id` heads the ids of the parts that take the focus, which keep it when they are drawn anew. */
export function ReportBody({ id, text }: { id: string; text: string }) {
  const blocks = useMemo(() => reportBlocks(text), [text]);
  return (
    <div class="report-body">
      {blocks.map((block, index) => (
        <BlockPart key={index} id={id + "-" + index} block={block} />
      ))}
    </div>
  );
}

function BlockPart({ id, block }: { id: string; block: Block }) {
  switch (block.kind) {
    case "paragraph":
      return (
        <p>
          <Inlines parts={block.content} />
        </p>
      );
    case "heading":
      return block.size === 1 ? (
        <h3>
          <Inlines parts={block.content} />
        </h3>
      ) : (
        <h4>
          <Inlines parts={block.content} />
        </h4>
      );
    case "list":
      return (
        <ListPart first={block.first}>
          {block.items.map((item, index) => (
            <ListItemPart key={index} {...item} />
          ))}
        </ListPart>
      );
    case "code":
      return (
        <pre id={id} tabIndex={0} data-scrolls="">
          {block.text}
        </pre>
      );
    case "table":
      return <TablePart id={id} {...block} />;
  }
}

function ListPart({ first, children }: { first: number | null; children: ComponentChildren }) {
  return first === null ? <ul>{children}</ul> : <ol start={first}>{children}</ol>;
}

function ListItemPart({ content, below }: ListItem) {
  return (
    <li>
      <Inlines parts={content} />
      {below.map(({ first, items }, index) => (
        <ListPart key={index} first={first}>
          {items.map((item, at) => (
            <li key={at}>
              <Inlines parts={item} />
            </li>
          ))}
        </ListPart>
      ))}
    </li>
  );
}

function TablePart({ id, head, rows }: { id: string; head: Inline[][]; rows: Inline[][][] }) {
  return (
    <div
      class="report-table"
      id={id}
      role="region"
      aria-label="Table"
      tabIndex={0}
      data-scrolls=""
    >
      <table>
        <thead>
          <tr>
            {head.map((cell, index) => (
              <th key={index} scope="col">
                <Inlines parts={cell} />
              </th>
            ))}
          </tr>
        </thead>
        <tbody>
          {rows.map((row, at) => (
            <tr key={at}>
              {row.map((cell, index) => (
                <td key={index}>
                  <Inlines parts={cell} />
                </td>
              ))}
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}

function Inlines({ parts }: { parts: Inline[] }) {
  return (
    <>
      {parts.map((part, index) => (
        <InlinePart key={index} part={part} />
      ))}
    </>
  );
}

function InlinePart({ part }: { part: Inline }) {
  let drawn = <>{part.text}</>;
  if (part.kind === "code") drawn = <code>{part.text}</code>;
  else if (part.kind === "link") drawn = <LinkPart text={part.text} address={part.address} />;
  if (part.italic) drawn = <em>{drawn}</em>;
  return part.bold ? <strong>{drawn}</strong> : drawn;
}

/* Where a link leads is said beside it, since its text can claim anything. */
function LinkPart({ text, address }: { text: string; address: string }) {
  return (
    <>
      <OutsideLink href={address} label={text} />
      {text !== address && <span class="address">{" (" + address + ")"}</span>}
    </>
  );
}
