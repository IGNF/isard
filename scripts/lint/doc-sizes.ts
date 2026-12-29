/**
 * The modules' sizes the docs quote stay near their budgets, checked in `bun run lint`: each `~N KB` of the modules'
 * table in `docs/architecture.md`, and the engine's in the README, within 10 % of its budget in
 * `scripts/build/size.ts` (a budget is the size measured when it was set, plus about 5 %). A budget raised or lowered
 * without the docs' figure fails here rather than leaving a reader with a size of last month. No build needed.
 *
 *   bun scripts/lint/doc-sizes.ts
 */

import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { MODULES } from '../build/modules.ts';
import { BUDGETS } from '../build/size.ts';

const root = join(import.meta.dir, '../..');
const TOLERANCE = 0.1;
const budgets: Record<string, number> = BUDGETS;

/** The budget a module's file is held to (an embedded module's counts its bindings, under its own name:
 * `isard_geodesy`, `isard_geodesy_texts`) */
const budgetOf = (module: string): number | undefined => budgets[module] ?? budgets[module.replace(/_bg\.wasm$/, '')];

/** The `| \`module\` | ~N KB |` rows of a table: each module and its size */
export const quotedSizes = (text: string): [string, number][] =>
  [...text.matchAll(/^\| `([\w.]+\.wasm)` +\| ~([\d.]+) KB/gm)].map((m) => [m[1] ?? '', Number(m[2])]);

const architecture = readFileSync(join(root, 'docs/architecture.md'), 'utf8');
const readme = readFileSync(join(root, 'README.md'), 'utf8');
const engine = /some (\d+) KB gzipped through WebGPU/.exec(readme);
const quoted: [string, string, number][] = [
  ...quotedSizes(architecture).map(([module, kb]): [string, string, number] => ['docs/architecture.md', module, kb]),
  ...(engine ? [['README.md', 'isard_webgpu_bg.wasm', Number(engine[1])] as [string, string, number]] : []),
];

// The sentence or the table reworded: a check of nothing would pass
if (!engine || quoted.length < 2) throw new Error('doc sizes: no size found in README.md or docs/architecture.md');

const rows = new Set(quoted.map(([, module]) => module.replace(/_bg\.wasm$/, '')));
const absent = MODULES.filter(({ name }) => !rows.has(name)).map(
  ({ name }) => `docs/architecture.md has no row for ${name}_bg.wasm`,
);
const wrong = quoted.flatMap(([file, module, kb]) => {
  const budget = budgetOf(module);

  if (budget === undefined) return [`${file} quotes ${module}, which has no budget`];
  if (Math.abs(kb - budget) / budget > TOLERANCE) {
    return [`${file} quotes ${module} at ${kb} KB, its budget is ${budget} KB: update the figure`];
  }

  return [];
});

const found = [...absent, ...wrong];

if (found.length > 0) {
  console.error(`The sizes the docs quote\n  ${found.join('\n  ')}`);
  process.exit(1);
}
console.log(`doc sizes: the ${quoted.length} sizes quoted are within ${TOLERANCE * 100} % of their budgets`);
