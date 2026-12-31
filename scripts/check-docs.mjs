#!/usr/bin/env node
/* Checks the documents: every link into the tree resolves, headings included. With
   `--binary <path>`, every `agent-board` command that a document names must also be one that this
   binary knows. Links to other sites are listed, never followed. */
import { execFileSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { parseArgs } from "node:util";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");

/* Asked for their help, these would run, so the top-level help alone says they exist. */
const NEVER_RUN = ["event", "serve", "start-note"];
/* Commands that are on purpose in no help. */
const NOT_IN_HELP = ["install", "launch-shell"];
const WITH_SUBCOMMANDS = ["deployment", "devices", "noctalia", "push"];

const { values } = parseArgs({ options: { binary: { type: "string" } } });

function documents() {
  const docs = fs
    .readdirSync(path.join(root, "docs"), { recursive: true })
    .filter((name) => name.endsWith(".md"))
    .map((name) => path.join("docs", name));
  return [
    "README.md",
    "CLAUDE.md",
    "noctalia/agent-board/README.md",
    ...docs.sort(),
  ];
}

/* The lines of a document, each with whether it is inside a fenced block. */
function lines(document) {
  let fenced = false;
  return fs
    .readFileSync(path.join(root, document), "utf8")
    .split("\n")
    .map((text) => {
      const fence = text.trimStart().startsWith("```");
      const line = { text, fenced: fenced || fence };
      if (fence) fenced = !fenced;
      return line;
    });
}

/* The anchors that GitHub gives to the headings of a document. */
function anchors(document) {
  const counts = new Map();
  const found = new Set();
  for (const { text, fenced } of lines(document)) {
    const heading = !fenced && /^#{1,6} (.*)$/.exec(text);
    if (!heading) continue;
    const base = heading[1]
      .replace(/\[([^\]]*)\]\([^)]*\)/g, "$1")
      .trim()
      .toLowerCase()
      .replace(/[^\p{L}\p{N}_\- ]/gu, "")
      .replaceAll(" ", "-");
    const count = counts.get(base) ?? 0;
    counts.set(base, count + 1);
    found.add(count === 0 ? base : `${base}-${count}`);
  }
  return found;
}

function links(document) {
  const prose = lines(document)
    .filter((line) => !line.fenced)
    .map((line) => line.text)
    .join("\n")
    .replace(/`[^`]*`/g, "``");
  const targets =
    /\]\(\s*<?([^)\s>]+)>?[^)]*\)|\b(?:src|srcset|href)="([^"]+)"/g;
  return [...prose.matchAll(targets)].map((match) => match[1] ?? match[2]);
}

function brokenLinks(external) {
  const broken = [];
  for (const document of documents()) {
    for (const link of links(document)) {
      if (/^[a-z][a-z+.-]*:/i.test(link)) {
        external.add(link);
        continue;
      }
      const [file, anchor] = link.split("#");
      const target = file
        ? path.join(path.dirname(document), decodeURI(file))
        : document;
      if (!fs.existsSync(path.join(root, target))) {
        broken.push(`${document}: no file for ${link}`);
      } else if (
        anchor &&
        target.endsWith(".md") &&
        !anchors(target).has(anchor)
      ) {
        broken.push(`${document}: no heading for ${link}`);
      }
    }
  }
  return broken;
}

/* The `agent-board <command> [<word>]` that the code of a document names, each once. */
function namedCommands() {
  const command =
    /^(?:\$ )?(?:[^\s`]*\/)?agent-board\s+([a-z][a-z-]*)(?:\s+([a-z][a-z-]*))?/;
  const named = new Map();
  for (const document of documents()) {
    const all = lines(document);
    const blocks = all
      .filter((line) => line.fenced)
      .map((line) => line.text.trim());
    const spans = all
      .filter((line) => !line.fenced)
      .map((line) => line.text)
      .join("\n")
      .matchAll(/`([^`]+)`/g);
    for (const code of [...blocks, ...[...spans].map((span) => span[1])]) {
      const match = command.exec(code);
      if (!match) continue;
      const [, name, word] = match;
      const words =
        word && WITH_SUBCOMMANDS.includes(name) ? [name, word] : [name];
      named.set(words.join(" "), { words, document });
    }
  }
  return [...named.values()];
}

function unknownCommands(binary) {
  const home = fs.mkdtempSync(path.join(os.tmpdir(), "agent-board-docs-"));
  const env = {
    HOME: home,
    PATH: process.env.PATH,
    AGENT_BOARD_STATE: path.join(home, "state"),
    AGENT_BOARD_PRIVATE_DIR: path.join(home, "private"),
    AGENT_BOARD_RUNTIME_DIR: home,
    AGENT_BOARD_PORT: "1",
    XDG_RUNTIME_DIR: home,
  };
  const help = (words) => {
    try {
      return execFileSync(binary, [...words, "--help"], {
        env,
        encoding: "utf8",
        stdio: ["ignore", "pipe", "ignore"],
        timeout: 10_000,
      });
    } catch {
      return null;
    }
  };
  try {
    const top = help([]);
    if (top === null) throw new Error(`${binary} --help failed`);
    return namedCommands()
      .filter(({ words }) => {
        const [name] = words;
        if (NOT_IN_HELP.includes(name)) return false;
        if (NEVER_RUN.includes(name)) return !top.split(/\s+/).includes(name);
        return help(words) === null;
      })
      .map(
        ({ words, document }) =>
          `${document}: no command agent-board ${words.join(" ")}`,
      );
  } finally {
    fs.rmSync(home, { recursive: true, force: true });
  }
}

const external = new Set();
const failures = brokenLinks(external);
if (values.binary)
  failures.push(...unknownCommands(path.resolve(values.binary)));
console.log(
  `Links to other sites, not followed:\n  ${[...external].sort().join("\n  ")}`,
);
if (failures.length > 0) {
  console.error(failures.join("\n"));
  process.exitCode = 1;
}
