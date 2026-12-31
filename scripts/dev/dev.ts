/**
 * Builds quickly, serves the demo and the examples (`serve.ts`), then builds again what a change reaches. The page is
 * reloaded by hand.
 *
 * - The TypeScript of the package, of the widgets, of the demo or of an example: the bundles alone.
 * - The Rust or the WGSL (`crates/`, `bindings/`): the modules Cargo compiles again, then the bundles.
 *
 * A build that fails says why and leaves the last one served. The first build compiles every module, without the
 * release's optimizations: `build.ts --quick`.
 *
 *   bun run dev              the demo and the examples
 *   bun run dev --bench      and the benchmark's pages
 */
import { watch } from 'node:fs';
import { join } from 'node:path';

const root = join(import.meta.dir, '../..');
const bench = process.argv.includes('--bench');
const MODULES = ['crates', 'bindings'];
const BUNDLES = [
  'packages/typescript/src',
  'packages/ui/src',
  'examples',
  'apps/demo/src',
  ...(bench ? ['apps/bench/src'] : []),
];
/** An editor writes several files at once: they are waited for this long */
const SETTLE_MS = 100;

/** Whether a build reads the file: not what it writes itself, nor what the server gives as it is */
const isRead = (path: string): boolean =>
  !/(^|[/\\])(dist|generated|node_modules|target)([/\\]|$)/.test(path) && !/(\.(md|html|css)|~)$/.test(path);

/** The build run, its output shown: whether it succeeded */
const build = async (...flags: string[]): Promise<boolean> => {
  const command = ['bun', 'scripts/build/build.ts', '--quick', ...(bench ? ['--bench'] : []), ...flags];
  const started = performance.now();
  const succeeded = (await Bun.spawn(command, { cwd: root, stdio: ['ignore', 'inherit', 'inherit'] }).exited) === 0;
  const seconds = ((performance.now() - started) / 1000).toFixed(1);

  console.log(succeeded ? `built in ${seconds} s` : 'the build failed: the last one is still served');

  return succeeded;
};

let changed: 'modules' | 'bundles' | undefined;
// The first build, below
let building = true;

/** Builds until no change is left, one build at a time */
const rebuild = async (): Promise<void> => {
  if (building) return;

  building = true;

  while (changed) {
    await Bun.sleep(SETTLE_MS);

    const flags = changed === 'modules' ? [] : ['--bundles'];

    changed = undefined;
    await build(...flags);
  }

  building = false;
};

const watchFolders = (folders: string[], what: 'modules' | 'bundles'): void =>
  folders.forEach((folder) => {
    watch(join(root, folder), { recursive: true }, (_, path) => {
      if (!path || !isRead(path)) return;

      // The modules' build makes the bundles too
      changed = changed === 'modules' ? changed : what;
      void rebuild();
    });
  });

watchFolders(MODULES, 'modules');
watchFolders(BUNDLES, 'bundles');

if (!(await build())) process.exit(1);

await import('./serve.ts');

// What was saved during the first build
building = false;
void rebuild();
