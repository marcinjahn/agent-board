/* The text of `THIRD-PARTY.md`, made from the lockfile's packages and the vendored directories. */

import fs from "node:fs";
import path from "node:path";

const LICENCE_FILE = /^(licen[cs]es?|copying|notice)([.-].*)?$/i;

const FONT_DIRECTORIES = ["vendor/nerd-fonts", "vendor/nerd-fonts-2"];

function licenceFiles(directory) {
  const names = fs
    .readdirSync(directory)
    .filter((name) => LICENCE_FILE.test(name))
    .sort();
  if (names.length === 0) throw new Error(`No licence file in ${directory}.`);
  return names;
}

function licenceTexts(directory) {
  return licenceFiles(directory).map((name) => {
    const text = fs.readFileSync(path.join(directory, name), "utf8");
    return "```text\n" + text.replace(/\r\n/g, "\n").trim() + "\n```";
  });
}

function found(text, pattern, what) {
  const value = text.match(pattern)?.[1];
  if (!value) throw new Error(`Cannot find ${what}.`);
  return value;
}

function packageSections(root, packages) {
  return [...packages]
    .sort((a, b) => (a.location < b.location ? -1 : 1))
    .flatMap(({ location, name, version, licence }) => [
      `### ${name} ${version}`,
      `Licence: ${licence}`,
      ...licenceTexts(path.join(root, "web", location)),
    ]);
}

function vt100Sections(root) {
  const directory = path.join(root, "vendor", "vt100");
  const manifest = fs.readFileSync(path.join(directory, "Cargo.toml"), "utf8");
  const version = found(manifest, /^version = "([^"]+)"/m, "vt100's version");
  return [
    `## vt100 ${version}`,
    "A patched copy, in `vendor/vt100`; [what was changed](vendor/vt100/PATCHED.md).",
    ...licenceTexts(directory),
  ];
}

/* The rows of the README's table of icon sets, as name, upstream and licence. */
function iconSets(readme) {
  const lines = readme.split("\n");
  const header = lines.findIndex((line) => /^\|\s*Icon set\s*\|/.test(line));
  if (header < 0) throw new Error("A font's README has no table of icon sets.");
  const rows = [];
  for (const line of lines.slice(header + 2)) {
    if (!line.startsWith("|")) break;
    const [, name, upstream, , licence] = line.split("|").map((c) => c.trim());
    rows.push(`- ${name} (${upstream}): ${licence}`);
  }
  return rows.join("\n");
}

function fontSections(root, location) {
  const directory = path.join(root, location);
  const readme = fs.readFileSync(path.join(directory, "README.md"), "utf8");
  const version = found(readme, /^- Version: `([^`]+)`/m, "a font's version");
  const links = licenceFiles(directory)
    .map((name) => `[\`${name}\`](${location}/${name})`)
    .join(", ");
  return [
    `## Nerd Fonts symbols ${version}`,
    `The font in \`${location}\`, described in [its README](${location}/README.md). Licence texts: ${links}.`,
    "The sets of glyphs in it:",
    iconSets(readme),
  ];
}

export function thirdPartyNotices(root, packages) {
  return (
    [
      "# Third-party notices",
      "What the board bundles that others made. The Rust crates that the binary is built from are not listed here; `Cargo.lock` names them.",
      "This file is generated: change it with `npm run licences -- --write` in `web/`.",
      "## Packages of the page",
      ...packageSections(root, packages),
      ...vt100Sections(root),
      ...FONT_DIRECTORIES.flatMap((location) => fontSections(root, location)),
      "## Icons",
      "The icons of the page (`web/src/drawings.ts`) and of the app are drawn for this project, under its own [licence](LICENSE). No icon set of others is bundled besides the glyphs of the fonts above.",
    ].join("\n\n") + "\n"
  );
}
