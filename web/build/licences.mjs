/* Checks the licences of the packages that can end up in the page against the list in `deny.toml`,
   which holds for the Rust crates as well, and that `THIRD-PARTY.md` is up to date. With `--write`
   it writes that file. */

import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

import { thirdPartyNotices } from "./third-party.mjs";

/* The strings of `allow` in the `[licenses]` table. */
export function allowedLicences(denyToml) {
  const table = denyToml.match(/^\[licenses\]\s*$([^]*?)(?=^\[|(?![^]))/m)?.[1];
  const list = table
    ?.replace(/^\s*#.*$/gm, "")
    .match(/^allow\s*=\s*\[([^\]]*)\]/m)?.[1];
  const licences = [...(list ?? "").matchAll(/"([^"]+)"/g)].map(
    ([, licence]) => licence,
  );
  if (licences.length === 0)
    throw new Error("deny.toml has no list of allowed licences.");
  return licences;
}

/* Whether an SPDX expression can be met with allowed licences only. */
export function isAllowed(expression, allowed) {
  const tokens = expression.match(/[()]|[^\s()]+/g) ?? [];
  let position = 0;

  const take = (token) => tokens[position] === token && ++position > 0;

  function either() {
    let met = both();
    while (take("OR")) met = both() || met;
    return met;
  }

  function both() {
    let met = single();
    while (take("AND")) met = single() && met;
    return met;
  }

  function single() {
    if (take("(")) {
      const met = either();
      return take(")") && met;
    }
    let licence = tokens[position++];
    if (take("WITH")) licence += ` WITH ${tokens[position++]}`;
    return allowed.includes(licence);
  }

  const met = either();
  return met && position === tokens.length;
}

/* Every package of a lockfile that is not for development only, with whether it may be used. */
export function runtimePackages(lockfile, allowed) {
  return Object.entries(lockfile.packages)
    .filter(([location, { dev }]) => location !== "" && !dev)
    .map(([location, { name, version, license }]) => ({
      location,
      name: name ?? location.split("node_modules/").at(-1),
      version,
      licence: license,
      allowed: typeof license === "string" && isAllowed(license, allowed),
    }));
}

function main() {
  const web = path.join(import.meta.dirname, "..");
  const read = (...file) => fs.readFileSync(path.join(web, ...file), "utf8");
  const packages = runtimePackages(
    JSON.parse(read("package-lock.json")),
    allowedLicences(read("..", "deny.toml")),
  );
  for (const { name, version, licence } of packages)
    console.log(`${name} ${version}: ${licence ?? "no licence"}`);

  const refused = packages.filter(({ allowed }) => !allowed);
  if (refused.length > 0) {
    const names = refused.map(({ name, version }) => `${name} ${version}`);
    console.error(`Not allowed by deny.toml: ${names.join(", ")}`);
    process.exitCode = 1;
    return;
  }

  const root = path.join(web, "..");
  const notices = path.join(root, "THIRD-PARTY.md");
  const expected = thirdPartyNotices(root, packages);
  if (process.argv.includes("--write")) fs.writeFileSync(notices, expected);
  else if (
    !fs.existsSync(notices) ||
    read("..", "THIRD-PARTY.md") !== expected
  ) {
    console.error(
      "THIRD-PARTY.md is out of date. Run `npm run licences -- --write` in web/.",
    );
    process.exitCode = 1;
  }
}

// Through a linked directory the two paths differ, and the check would pass without having run.
if (
  process.argv[1] &&
  fs.realpathSync(process.argv[1]) === fileURLToPath(import.meta.url)
)
  main();
