/**
 * Each crate in Cargo's layout (docs/contribute/domain.md, rule 6), checked in `bun run lint`: those of `crates/` (the
 * target architecture), of `legacy/crates/` (the former base, frozen), the Rust applications of `apps/` (a folder with a
 * `Cargo.toml`, `apps/native`) and the WebAssembly modules' crates of `bindings/` (`bindings/geodesy`):
 *
 * - at its root only `Cargo.toml`, `README.md`, `build.rs` and the folders `src/` (the code, each module's unit tests
 *   inline at its end, `scripts/lint/inline-tests.ts`), `tests/` (integration and acceptance tests, through the public API),
 *   `benches/` and `data/` (the crate's own data and fixtures);
 * - in `src/` only Rust and WGSL: a fixture or a data file goes to `data/`;
 * - in `tests/` and `benches/` only Rust;
 * - the code of `src/` reads no file outside its crate's `src/` and `data/` (`include_str!`, `include_bytes!`, a path
 *   joined to `CARGO_MANIFEST_DIR`): a test reading the repository's shared fixtures (`tests/fixtures/`) or an
 *   example's data tests the crate from outside, so it is an integration test, in `tests/`.
 *
 *   bun scripts/lint/crate-layout.ts
 */

import { existsSync, readdirSync, readFileSync, statSync } from 'node:fs';
import { dirname, join, relative, resolve } from 'node:path';

const root = join(import.meta.dir, '../..');
/** The folders gathering crates: the target's and the former base's */
const crateRoots = [join(root, 'crates'), join(root, 'legacy/crates')];
/** The folders of entry points, a crate in some of their folders: the applications and the WebAssembly modules */
const entryPoints = [join(root, 'apps'), join(root, 'bindings')];

const ROOT_FILES = new Set(['Cargo.toml', 'README.md', 'build.rs']);
const ROOT_FOLDERS = new Set(['src', 'tests', 'benches', 'data']);
/** What each folder may hold */
const SOURCES: Record<string, RegExp> = { src: /\.(rs|wgsl)$/, tests: /\.rs$/, benches: /\.rs$/ };
/** A file included by its path, relative to the source */
const INCLUDE = /include(?:_str|_bytes)!\(\s*"([^"]+)"/g;
/** A string literal */
const LITERAL = /"([^"\\]*)"/g;

/** Every file under a folder */
const filesOf = (dir: string): string[] =>
  readdirSync(dir).flatMap((name) => {
    const path = join(dir, name);

    return statSync(path).isDirectory() ? filesOf(path) : [path];
  });

/** Whether `path` lies in one of the crate's own folders that its code may read */
const readable = (crate: string, path: string) =>
  ['src', 'data'].some((folder) => !relative(join(crate, folder), path).startsWith('..'));

/** What is wrong with the crate at `crate` (an absolute path) */
const problemsOf = (crate: string): string[] => {
  const name = relative(root, crate);
  const entries = readdirSync(crate);
  const misplaced = entries
    .filter((entry) => (statSync(join(crate, entry)).isDirectory() ? !ROOT_FOLDERS.has(entry) : !ROOT_FILES.has(entry)))
    .map((entry) => `${name}/${entry}: not a crate's file or folder (src, tests, benches, data)`);
  const foreign = Object.entries(SOURCES)
    .filter(([folder]) => entries.includes(folder))
    .flatMap(([folder, allowed]) =>
      filesOf(join(crate, folder))
        .filter((file) => !allowed.test(file))
        .map((file) => `${relative(root, file)}: data in ${folder}/, its place is ${name}/data/`),
    );
  const reads = entries.includes('src')
    ? filesOf(join(crate, 'src'))
        .filter((file) => file.endsWith('.rs'))
        .flatMap((file) => {
          const text = readFileSync(file, 'utf8');
          const included = [...text.matchAll(INCLUDE)].map((m) => resolve(dirname(file), m[1] ?? ''));
          // A path joined to the crate's folder: the literals of the line that names it (`.join("src")`,
          // `format!("{}/data/…", env!("CARGO_MANIFEST_DIR"))`), each up to its first placeholder
          const joined = text
            .split('\n')
            .filter((line) => line.includes('CARGO_MANIFEST_DIR'))
            .flatMap((line) => [...line.matchAll(LITERAL)].map((m) => m[1] ?? ''))
            .filter((literal) => literal !== 'CARGO_MANIFEST_DIR')
            .map((literal) => literal.replace(/^\{\}/, '').replace(/^\//, '').split('{')[0] ?? '')
            .filter((path) => path !== '')
            .map((path) => resolve(crate, path));

          return [...included, ...joined]
            .filter((path) => !readable(crate, path))
            .map(
              (path) =>
                `${relative(root, file)} reads ${relative(root, path)}: outside its crate's src/ and data/, a test of ` +
                'it belongs in tests/',
            );
        })
    : [];

  return [...misplaced, ...foreign, ...reads];
};

const folders = (dir: string) =>
  readdirSync(dir)
    .map((name) => join(dir, name))
    .filter((path) => statSync(path).isDirectory());
// A folder of `crates/` without a manifest gathers crates of one kind (`legacy/crates/renderers/`): theirs are checked
const crateFolders = crateRoots
  .flatMap(folders)
  .flatMap((folder) =>
    existsSync(join(folder, 'Cargo.toml'))
      ? [folder]
      : folders(folder).filter((sub) => existsSync(join(sub, 'Cargo.toml'))),
  );
const names = [
  ...crateFolders,
  ...entryPoints.flatMap(folders).filter((entryPoint) => existsSync(join(entryPoint, 'Cargo.toml'))),
];
const found = names.flatMap(problemsOf);

if (found.length > 0) {
  console.error(`A crate's layout (docs/contribute/domain.md, rule 6):\n  ${found.join('\n  ')}`);
  process.exit(1);
}
console.log(`crate layout: ${names.length} crates in src/, tests/, benches/ and data/`);
