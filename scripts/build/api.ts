/**
 * Every binding of the public API made again from its Rust declarations: `isard api` reads them (wherever they are in
 * the workspace) into `scripts/build/api.json`, `api/patterns.ts` reads that as the API's patterns (feature layers,
 * settings), each target of `api/targets/` writes its binding (the TypeScript facade, React, the web component,
 * Python), then the files made from them by their own scripts (React Native's names, the Python reference).
 * `--check` changes nothing and fails if any of them is not the one the declarations make (the lint, so the CI).
 *
 *   bun run api                         rust → api.json → every binding
 *   bun scripts/build/api.ts --check    the same, compared
 */
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { $ } from 'bun';
import type { Api } from './api/model.ts';
import { apply } from './api/output.ts';
import { modelOf } from './api/patterns.ts';
import type { Target } from './api/target.ts';
import { element } from './api/targets/element.ts';
import { python } from './api/targets/python.ts';
import { react } from './api/targets/react.ts';
import { pythonReference, reactNative } from './api/targets/references.ts';
import { typescript } from './api/targets/typescript.ts';

/** The targets, in the order they run: the bindings, then the files made from them */
const TARGETS: Target[] = [typescript, react, element, python, reactNative, pythonReference];

const root = join(import.meta.dir, '../..');
const check = process.argv.includes('--check');

await $`cargo run -q -p isard-tools -- api ${check ? ['--check'] : []}`.cwd(root);

const api: Api = JSON.parse(readFileSync(join(import.meta.dir, 'api.json'), 'utf8'));
const model = modelOf(api);
const changed = await apply(
  root,
  TARGETS.flatMap((target) => target.outputs(model)),
  check,
);
const notes: string[] = [];
const failed: string[] = [];

for (const target of TARGETS) {
  const command = target.command?.(check);

  if (!command) continue;
  if (command.skipped) {
    notes.push(`${target.name}: skipped, ${command.skipped}`);
    continue;
  }

  const result = await $`${command.run}`.cwd(root).nothrow().quiet();

  if (result.exitCode !== 0) failed.push(`${target.name}: ${result.stderr.toString() || result.stdout.toString()}`);
}

notes.forEach((note) => {
  console.log(note);
});
const stale = check ? [...changed, ...failed] : failed;

if (!check)
  changed.forEach((path) => {
    console.log(`written: ${path}`);
  });
if (stale.length > 0) {
  console.error(`Not what the declarations make (bun run api):\n  ${stale.join('\n  ')}`);
  process.exit(1);
}
console.log(
  `${model.featureLayers.length} feature layers, ${model.settings.length} settings, ${TARGETS.length} targets${check ? ': as declared' : ''}`,
);
