/**
 * Size budget of what the package ships, run at the end of `bun run build` (so by the checks too): the gzipped size
 * of the engines, of the package's modules, of the engines' bindings and of the workers, printed, and the build failed
 * if one is over its budget. `bun scripts/build/size.ts` checks the last build again.
 *
 * A budget is 5 % above the size measured when it was last set: a growth is a decision, not an accident. To raise one
 * deliberately, write the new gzipped size printed by the build, in the commit that makes the code bigger, and correct
 * its reason (what it is made of, why it is there): what it was before is git's to say
 * (`git log -L '/name: .isard_map./,+8:scripts/build/modules.ts'`). A WebAssembly module's is in its row of
 * `scripts/build/modules.ts` (`kilobytes`, then `bun scripts/lint/wasm-modules.ts --write` for the docs' table); the
 * others are below (`MEASURED`).
 *
 *   bun scripts/build/size.ts        the last build checked again
 *
 * Reading the output: a line per budget, its raw size, its gzipped size, the budget and how much of it is used; the
 * package's modules then folder by folder (no budget of their own: where a growth is). `OVER BUDGET` marks a size
 * past its budget, and the build fails naming it.
 */
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { fileOf, isEmbedded, MODULES } from './modules.ts';
import { refuseQuickBuild } from './quick.ts';

/** What ships besides the WebAssembly modules, measured in gzipped KB (1024 bytes, gzip level 9) */
const MEASURED = {
  /** The package's modules (every .js under dist, its folders included, but the workers and the bindings in
   * dist/generated/wasm, budgets of their own), all together; each gzipped on its own here, smaller minified in an
   * application's bundle, and many in it only when imported */
  modules: 292.5,
  /** The engine's JavaScript bindings through WebGPU and the point cloud module's (wasm-bindgen), their doc comments
   * included: wasm-bindgen copies them as JSDoc */
  bindings: 55.5,
  /** The other fetched modules' bindings in dist/generated/wasm (wasm-bindgen), the workers' ones bundled in
   * `decoder.worker.js` too */
  'other bindings': 79,
  /** The decoding worker (3D Tiles, glTF, COPC), with the bindings of the modules it runs */
  'decoder.worker.js': 25,
  /** The decoding jobs as a file for a page without decoding workers (`workers: false`), loaded by URL when its first
   * job is asked for; the same code as `decoder.worker.js`, plus the module that hands the jobs to the page */
  'decoder.page.js': 24.7,
};

/** How far above its measured size a budget is */
const MARGIN = 1.05;

const root = join(import.meta.dir, '../..');
const dist = join(root, 'packages/typescript/dist');

/** Each file's raw and gzipped size, read and compressed once: the modules are measured in all and by folder */
const sizes = new Map<string, { raw: number; gzip: number }>();

const sizeOf = (file: string) => {
  const known = sizes.get(file);

  if (known) return known;

  const bytes = readFileSync(join(dist, file));
  const size = { raw: bytes.length, gzip: Bun.gzipSync(bytes, { level: 9 }).length };

  sizes.set(file, size);

  return size;
};

const measure = (files: string[]): { raw: number; gzip: number } =>
  files.map(sizeOf).reduce((a, b) => ({ raw: a.raw + b.raw, gzip: a.gzip + b.gzip }), { raw: 0, gzip: 0 });

const kb = (bytes: number) => `${(bytes / 1024).toFixed(1)} KB`;

/** Prints the modules' gzipped size folder by folder (`.` the top level, `generated` all the generated ones), so that a
 * growth shows where it is */
const printFolders = (modules: string[]) => {
  const folderOf = (file: string) => (file.includes('/') ? file.slice(0, file.indexOf('/')) : '.');
  const folders = [...new Set(modules.map(folderOf))].sort();

  folders.forEach((folder) => {
    const files = modules.filter((file) => folderOf(file) === folder);
    const { raw, gzip } = measure(files);

    console.log(
      `    ${`${folder} (${files.length})`.padEnd(20)} ${kb(raw).padStart(10)} raw ${kb(gzip).padStart(10)} gzip`,
    );
  });
};

/** The modules whose bindings have a budget of their own: the engine's, and the first point cloud's */
const FIRST_BINDINGS = ['isard_webgpu', 'isard_points'];

/** Prints the sizes against their budgets; false if one is over, or if a file shipped has none */
export const checkSizes = (): boolean => {
  const modules = [...new Bun.Glob('**/*.js').scanSync(dist)]
    .filter((file) => !file.endsWith('.worker.js') && file !== 'decoder.page.js' && !file.startsWith('generated/wasm/'))
    .sort();
  const fetched = MODULES.filter((module) => !isEmbedded(module));
  const bindingsOf = (name: string) => `generated/wasm/${name}.js`;
  // Each size printed: its label, its files, the size it was measured at
  const groups: { name: string; files: string[]; measured: number }[] = [
    ...fetched.map((module) => ({ name: fileOf(module), files: [fileOf(module)], measured: module.kilobytes })),
    // An embedded module's bytes and its bindings
    ...MODULES.filter(isEmbedded).map(({ name, kilobytes }) => ({
      name,
      files: [`generated/wasm/${name}_wasm.js`, bindingsOf(name)],
      measured: kilobytes,
    })),
    { name: 'modules', files: modules, measured: MEASURED.modules },
    { name: 'bindings', files: FIRST_BINDINGS.map(bindingsOf), measured: MEASURED.bindings },
    {
      name: 'other bindings',
      files: fetched.filter(({ name }) => !FIRST_BINDINGS.includes(name)).map(({ name }) => bindingsOf(name)),
      measured: MEASURED['other bindings'],
    },
    { name: 'decoder.worker.js', files: ['decoder.worker.js'], measured: MEASURED['decoder.worker.js'] },
    { name: 'decoder.page.js', files: ['decoder.page.js'], measured: MEASURED['decoder.page.js'] },
  ];
  const grouped = new Set(groups.flatMap(({ files }) => files));
  // A file no budget counts would grow unseen
  const uncounted = [...new Bun.Glob('**/*.{js,wasm}').scanSync(dist)].filter((file) => !grouped.has(file));

  if (uncounted.length) {
    console.error(`Without a budget in scripts/build/modules.ts nor scripts/build/size.ts: ${uncounted.join(', ')}`);

    return false;
  }

  console.log('size (gzipped, against its budget: how much of it is used)');

  const overs = groups.flatMap(({ name, files, measured }) => {
    const { raw, gzip } = measure(files);
    const budget = measured * MARGIN * 1024;
    const over = gzip > budget;
    const label = name === 'modules' ? `${files.length} modules` : name;
    const used = `${((gzip / budget) * 100).toFixed(1)} %`;

    console.log(
      `  ${label.padEnd(22)} ${kb(raw).padStart(10)} raw ${kb(gzip).padStart(10)} gzip / ${kb(budget).padStart(10)} ${used.padStart(7)}${over ? '  OVER BUDGET' : ''}`,
    );

    if (name === 'modules') printFolders(files);

    return over ? [name] : [];
  });

  if (overs.length) {
    console.error(
      `Over budget: ${overs.join(', ')}. To raise a budget deliberately, see the head of scripts/build/size.ts`,
    );
  }

  return overs.length === 0;
};

if (import.meta.main) {
  refuseQuickBuild();
  if (!checkSizes()) process.exit(1);
}
