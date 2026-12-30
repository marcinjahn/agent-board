/* What the page build holds, which is all that a board gives to a browser. */

import assert from "node:assert";
import fs from "node:fs";
import path from "node:path";
import { test } from "vitest";

import { inlineScripts, PAGE } from "./page-files.js";

const WEB = path.join(import.meta.dirname, "..", "..");
const BUILD = path.join(WEB, "dist");
const PUBLIC = path.join(WEB, "public");
const THIRD_VIEW = path.join(WEB, "tests", "fixtures", "third-view");

if (!fs.existsSync(path.join(BUILD, "index.html")))
  throw new Error("There is no page build in web/dist: run `npm run build`.");

const HTML = read("index.html");
const ASSETS = fs.readdirSync(path.join(BUILD, "assets")).sort();
const SCRIPT = read(assetOf(".js"));
const STYLE = read(assetOf(".css"));

function read(file) {
  return fs.readFileSync(path.join(BUILD, file), "utf8");
}

function assetOf(extension) {
  const found = ASSETS.filter((file) => file.endsWith(extension));
  assert.strictEqual(found.length, 1, `${extension} files in assets/`);
  return path.join("assets", found[0]);
}

function tags(name) {
  return [...HTML.matchAll(new RegExp(`<${name}\\b[^>]*>`, "g"))].map(
    ([tag]) => tag,
  );
}

function attribute(tag, name) {
  return tag.match(new RegExp(`\\s${name}="([^"]*)"`))?.[1];
}

test("the page has one script and one stylesheet, with a hash in their names", () => {
  const scripts = tags("script").flatMap((tag) => attribute(tag, "src") ?? []);
  const stylesheets = tags("link")
    .filter((tag) => attribute(tag, "rel") === "stylesheet")
    .map((tag) => attribute(tag, "href"));

  assert.strictEqual(scripts.length, 1);
  assert.strictEqual(stylesheets.length, 1);
  assert.match(scripts[0], /^\.\/assets\/index-[\w-]{8}\.js$/);
  assert.match(stylesheets[0], /^\.\/assets\/index-[\w-]{8}\.css$/);
  assert.deepStrictEqual(
    ASSETS,
    [stylesheets[0], scripts[0]].map((file) => path.basename(file)).sort(),
  );
});

/* The page's service worker reads the files of the page from these attributes. */
test("the page names its one module script and its stylesheets by their addresses", () => {
  const modules = tags("script").filter(
    (tag) => attribute(tag, "type") === "module",
  );
  const stylesheets = tags("link").filter(
    (tag) => attribute(tag, "rel") === "stylesheet",
  );

  assert.strictEqual(modules.length, 1);
  assert.ok(attribute(modules[0], "src"));
  assert.ok(stylesheets.length >= 1);
  for (const tag of stylesheets) assert.ok(attribute(tag, "href"), tag);
});

test("the colour schemes are told before the stylesheet is asked for", () => {
  const schemes = tags("meta").find(
    (tag) => attribute(tag, "name") === "color-scheme",
  );
  const stylesheet = tags("link").find(
    (tag) => attribute(tag, "rel") === "stylesheet",
  );

  assert.ok(schemes && stylesheet);
  assert.ok(HTML.indexOf(schemes) < HTML.indexOf(stylesheet));
});

test("the page holds its one script of its own unchanged, before the stylesheet", () => {
  const own = inlineScripts(HTML);
  const stylesheet = tags("link").find(
    (tag) => attribute(tag, "rel") === "stylesheet",
  );

  assert.deepStrictEqual(own, inlineScripts(fs.readFileSync(PAGE, "utf8")));
  assert.strictEqual(own.length, 1);
  assert.ok(HTML.indexOf(own[0]) < HTML.indexOf(stylesheet));
});

test("the public files are in the build unchanged, and nothing else is", () => {
  const files = fs.readdirSync(PUBLIC);
  for (const file of files) {
    const [built, source] = [BUILD, PUBLIC].map((directory) =>
      fs.readFileSync(path.join(directory, file)),
    );
    assert.ok(built.equals(source), `${file} differs from web/public`);
    assert.ok(
      fs.lstatSync(path.join(BUILD, file)).isFile(),
      `${file} is no file of its own`,
    );
  }
  assert.deepStrictEqual(
    fs.readdirSync(BUILD).sort(),
    [...files, "assets", "index.html"].sort(),
  );
});

test("every address in the page is relative and leads to a file of the build", () => {
  const addresses = [...HTML.matchAll(/\s(?:src|href)="([^"]*)"/g)].map(
    ([, address]) => address,
  );
  assert.ok(addresses.length > 0);
  for (const address of addresses) {
    assert.doesNotMatch(address, /^(?:\/|[a-z][a-z0-9+.-]*:)/i);
    assert.ok(fs.existsSync(path.join(BUILD, address)), address);
  }
});

test("the stylesheet loads nothing from another site or under a hashed name", () => {
  const addresses = [...STYLE.matchAll(/url\(\s*["']?([^"')]*)/g)].map(
    ([, address]) => address,
  );
  assert.doesNotMatch(STYLE, /@import\b/);
  assert.deepStrictEqual(
    addresses.filter((address) => !address.startsWith("data:")),
    ["../symbols.ttf", "../symbols-v2.ttf"],
  );
});

test("the script loads no other script and names no file of assets/", () => {
  assert.doesNotMatch(
    SCRIPT,
    /\bimport\s*\(|\bimport\.meta\b|\bimportScripts\b|\bnew (?:Shared)?Worker\b/,
  );
  assert.doesNotMatch(SCRIPT, /^\s*(?:import|export)\b[^;]*["'`]/m);
  assert.ok(!SCRIPT.includes("assets/"));
  assert.ok(!SCRIPT.includes("sourceMappingURL"));
});

test("the licence of xterm.js is in the script and in the stylesheet", () => {
  const licence = fs.readFileSync(
    path.join(WEB, "node_modules", "@xterm", "xterm", "LICENSE"),
    "utf8",
  );
  assert.ok(SCRIPT.includes(licence.trim()));
  assert.match(STYLE, /The xterm\.js authors[^]*Permission is hereby granted/);
});

test("the shipped views are in the build and the made-up one is not", () => {
  const nameOf = (file) => path.parse(file).name;
  const shipped = fs.readdirSync(path.join(WEB, "src", "views")).map(nameOf);
  const madeUp = fs.readdirSync(THIRD_VIEW).map(nameOf);
  assert.ok(madeUp.length > 0);
  for (const name of shipped) assert.ok(SCRIPT.includes(name), name);
  for (const name of madeUp) assert.ok(!SCRIPT.includes(name), name);
});
