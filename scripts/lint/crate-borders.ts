/**
 * The borders Cargo does not see in the pure crates (docs/contribute/domain.md, rules 2 and 8), checked in
 * `bun run lint` by reading the sources and the manifests:
 *
 * - between crates of the domain: the layers never import the services nor the widgets, the map none of the three
 *   (`dependency-rule.ts` compares the levels only);
 * - between the modules of the graphic engine: each imports only those `ENGINE_MODULES` gives it;
 * - no file and no network: the crates of the domain and of the technique name neither `std::fs`, `std::net` nor `ureq`.
 *   They go through the ports of `isard-system`. The unit tests may read files.
 *
 *   bun scripts/lint/crate-borders.ts
 */

import { existsSync, readdirSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { crateDependencies, rustModules, shippedCode } from './trades.ts';

const root = join(import.meta.dir, '../..');

/** The crates of the domain each of these never depends on */
const NEVER_IMPORTS: Record<string, string[]> = {
  layers: ['services', 'widgets'],
  map: ['layers', 'services', 'widgets'],
};

const ENGINE = 'crates/technique/graphic-engine/src';

/** The modules each module of the graphic engine may import; the renderer, which draws what the others prepare, any */
const ENGINE_MODULES: Record<string, string[] | 'any'> = {
  formats: [],
  scene: ['formats'],
  spatial: [],
  streaming: ['spatial'],
  // For one constant, the width of the features' table (`FEATURE_TEXELS`), written into the WGSL that reads it
  shaders: ['renderer'],
  renderer: 'any',
};

/** The levels whose crates touch no file and no network */
const PURE_LEVELS = ['crates/domain', 'crates/technique'];

/** The dependencies of the domain's crate `name`, from its manifest, that it may not have */
export const forbiddenDependencies = (name: string, manifest: string): string[] =>
  crateDependencies(manifest)
    .filter((dependency) => NEVER_IMPORTS[name]?.includes(dependency))
    .map((dependency) => `crates/domain/${name} depends on ${dependency}: pass what it needs as a value or a port`);

/** What is wrong between the graphic engine's modules (`modules`: those each imports) */
export const engineProblems = (modules: Record<string, string[]>): string[] =>
  Object.entries(modules).flatMap(([module, uses]) => {
    const allowed = ENGINE_MODULES[module];

    if (allowed === undefined) return [`${ENGINE}: ${module} is not in \`ENGINE_MODULES\`: say what it may import`];
    if (allowed === 'any') return [];

    return uses
      .filter((used) => used in modules && !allowed.includes(used))
      .map((used) => `${ENGINE}: ${module} imports ${used}, it may import ${allowed.join(', ') || 'none'}`);
  });

/** The files and the network a Rust source names, its comments and its unit tests left out */
export const outsideAccess = (source: string): string[] => {
  const code = shippedCode(source);
  const named = [...code.matchAll(/\bstd::(?:fs|net)\b|\bureq\b/g)].map(([name]) => name);
  // `use std::{fs, net::TcpStream}`
  const grouped = [...code.matchAll(/\bstd::\{([^;]*);/g)].flatMap(([, names = '']) =>
    [...names.matchAll(/(?<![\w:])(fs|net)\b/g)].map(([name]) => `std::${name}`),
  );

  return [...new Set([...named, ...grouped])];
};

const dependencyProblems = (): string[] =>
  Object.keys(NEVER_IMPORTS).flatMap((name) =>
    forbiddenDependencies(name, readFileSync(join(root, 'crates/domain', name, 'Cargo.toml'), 'utf8')),
  );

const accessProblems = (): string[] =>
  PURE_LEVELS.flatMap((level) =>
    readdirSync(join(root, level))
      .map((crate) => `${level}/${crate}/src`)
      .filter((src) => existsSync(join(root, src)))
      .flatMap((src) =>
        readdirSync(join(root, src), { recursive: true, encoding: 'utf8' })
          .filter((file) => file.endsWith('.rs'))
          .flatMap((file) =>
            outsideAccess(readFileSync(join(root, src, file), 'utf8')).map(
              (name) => `${src}/${file} uses ${name}: a file or a request goes through a port of isard-system`,
            ),
          ),
      ),
  );

if (import.meta.main) {
  const found = [...dependencyProblems(), ...engineProblems(rustModules(ENGINE)), ...accessProblems()];

  if (found.length > 0) {
    console.error(`The crates' borders (docs/contribute/domain.md)\n  ${found.join('\n  ')}`);
    process.exit(1);
  }
  console.log(
    "crate borders: the layers without the services nor the widgets, the graphic engine's modules in their direction, no file nor network in the pure crates",
  );
}
