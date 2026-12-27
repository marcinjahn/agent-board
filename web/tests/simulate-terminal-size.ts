/* Looks for orders of messages after which the pages of one session disagree about its terminal
   size. The unit tests run the same model over few seeds.

     node tests/simulate-terminal-size.ts [seeds]              every setup, 200,000 seeds each
     node tests/simulate-terminal-size.ts <rule> <setup> <seed>  one seed, with its shortest steps

   Rules: `pages` (pages alone), `today` and `arbiter` (pages, server and session host). */

import { Follower } from "../src/rules/terminal-size.ts";
import { ARBITER, TODAY } from "./unit/terminal-size-arbiter.ts";
import { explainPages, PAGES_SETUPS, pagesScript, runPages } from "./unit/terminal-size-model.ts";
import {
  explain,
  type Rules,
  runSession,
  SESSION_SETUPS,
  sessionFromPages,
  sessionScript,
} from "./unit/terminal-size-session.ts";

const SEEDS = 200_000;
const EXAMPLES = 3;
const RULES = new Map<string, Rules>([
  ["today", TODAY],
  ["arbiter", ARBITER],
]);

function scenario(key: string, seed: number) {
  const pages = PAGES_SETUPS.get(key);
  if (pages) return sessionFromPages(pages, pagesScript(seed, pages));
  const setup = SESSION_SETUPS.get(key);
  if (!setup) {
    throw new Error(`setups: ${[...PAGES_SETUPS.keys(), ...SESSION_SETUPS.keys()].join(", ")}`);
  }
  return { setup, script: sessionScript(seed, setup) };
}

/* Counts by what is wrong, with the first seeds of each. */
class Tally {
  private readonly seeds = new Map<string, number[]>();

  add(failure: string | null, seed: number): void {
    if (failure) this.seeds.set(failure, [...(this.seeds.get(failure) ?? []), seed]);
  }

  get total(): number {
    return [...this.seeds.values()].reduce((sum, { length }) => sum + length, 0);
  }

  lines(): string[] {
    return [...this.seeds]
      .sort(([one], [other]) => (one < other ? -1 : 1))
      .map(([failure, all]) => `    ${all.length} ${failure} (${all.slice(0, EXAMPLES)})`);
  }
}

function report(title: string, run: () => string[]): void {
  const began = Date.now();
  for (const line of run()) console.log(line);
  /* Not on stdout, which is the same for every run. */
  console.error(`${title}: ${((Date.now() - began) / 1000).toFixed(1)} s`);
}

function simulatePages(key: string, seeds: number): string[] {
  const setup = PAGES_SETUPS.get(key)!;
  const tally = new Tally();
  for (let seed = 1; seed <= seeds; seed++) {
    tally.add(runPages(Follower, setup, pagesScript(seed, setup)), seed);
  }
  return [`pages ${key}: unsettled ${tally.total}`, ...tally.lines()];
}

function simulateSession(name: string, rules: Rules, key: string, seeds: number): string[] {
  const settled = new Tally();
  const whole = new Tally();
  const outcome = new Tally();
  for (let seed = 1; seed <= seeds; seed++) {
    const { setup, script } = scenario(key, seed);
    const result = runSession(rules, setup, script);
    settled.add(result.settled, seed);
    whole.add(result.whole, seed);
    outcome.add(result.outcome, seed);
  }
  return [
    `${name} ${key}: unsettled ${settled.total}, wrong ${whole.total}, ` +
      `without outcome ${outcome.total}`,
    ...whole.lines(),
    ...outcome.lines(),
  ];
}

function simulate(seeds: number): void {
  for (const key of PAGES_SETUPS.keys()) report(`pages ${key}`, () => simulatePages(key, seeds));
  for (const [name, rules] of RULES) {
    for (const key of [...PAGES_SETUPS.keys(), ...SESSION_SETUPS.keys()]) {
      report(`${name} ${key}`, () => simulateSession(name, rules, key, seeds));
    }
  }
}

function replay(rule: string, key: string, seed: number): string {
  if (rule === "pages" && PAGES_SETUPS.has(key)) return explainPages(Follower, key, seed);
  const rules = RULES.get(rule);
  if (!rules) throw new Error(`rules: pages (${[...PAGES_SETUPS.keys()]}), ${[...RULES.keys()]}`);
  const { setup, script } = scenario(key, seed);
  return explain(rules, `${key} seed ${seed}`, setup, script);
}

const args = process.argv.slice(2);
if (args.length === 3) console.log(replay(args[0], args[1], Number(args[2])));
else simulate(Number(args[0] ?? SEEDS));
