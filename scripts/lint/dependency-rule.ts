/**
 * The dependency rule (docs/architecture.md, "The pattern"), checked in `bun run lint`: the pure crates (the domain's,
 * the core, the formats') depend on no GPU and no browser. Neither wgpu, naga, web-sys, js-sys nor wasm-bindgen in their
 * dependencies, but optional ones behind the features that build their WebAssembly module (`module`, `js`); none of
 * the engine's or the command line's crates. Each pure crate's tree is read by `cargo tree` with every feature but
 * those, for every target. The backends besides wgpu (`isard-metal`) never reach wgpu: the second renderer proves the
 * scene stands without it (#529).
 *
 *   bun scripts/lint/dependency-rule.ts
 */

import { join } from 'node:path';
import { $ } from 'bun';

const root = join(import.meta.dir, '../..');

/** The crates without GPU, browser or I/O: the domain's, the core, the scene (its layers, drawn by any backend) */
const PURE = ['isard-geodesy', 'isard-core', 'isard-scene', 'isard-tiles3d', 'isard-lidar', 'isard-weather'];
/** What they never depend on, but through the features below */
const FORBIDDEN =
  /^(wgpu(-.*)?|naga|web-sys|js-sys|wasm-bindgen(-.*)?|isard-wgpu|isard-metal|isard-tools|isard-native)$/;
/**
 * The backends other than wgpu, each on its own API (#529: isard is not tied to one): never wgpu nor another
 * backend, so that what they draw proves the scene needs nothing of them
 */
const BACKENDS = ['isard-metal'];
const OTHER_BACKENDS = /^(wgpu(-.*)?|isard-wgpu)$/;
/** The engine both renderers drive: no GPU (its host may be a browser's: `host::web`) */
const GPU_FREE = ['isard-engine'];
const GPU = /^(wgpu(-.*)?|naga|isard-wgpu|isard-metal)$/;
/** The features that build a crate's module for the browser: they may bring wasm-bindgen and js-sys */
const MODULE_FEATURES = new Set(['module', 'js']);

interface Package {
  name: string;
  features: Record<string, string[]>;
  dependencies: { name: string; optional: boolean; rename?: string | null }[];
}

const metadata = (await $`cargo metadata --format-version 1 --no-deps`.cwd(root).quiet().json()) as {
  packages: Package[];
};

/** The features of a package that enable, directly or through others, one of `MODULE_FEATURES` */
const leadingToModule = (pkg: Package): Set<string> => {
  const leads = (feature: string, seen: Set<string>): boolean =>
    MODULE_FEATURES.has(feature) ||
    (pkg.features[feature] ?? []).some(
      (f) => !seen.has(f) && pkg.features[f] !== undefined && leads(f, new Set([...seen, f])),
    );

  return new Set(Object.keys(pkg.features).filter((f) => leads(f, new Set([f]))));
};

/** What is wrong with a pure crate */
const problemsOf = async (name: string): Promise<string[]> => {
  const pkg = metadata.packages.find((p) => p.name === name);

  if (!pkg) return [`${name}: not in the workspace`];

  const moduleOnly = leadingToModule(pkg);
  // Its own dependencies: a forbidden one optional, enabled by a module's features only
  const declared = pkg.dependencies
    .filter((d) => FORBIDDEN.test(d.name))
    .flatMap((d) => {
      const key = d.rename ?? d.name;
      const outside = Object.entries(pkg.features)
        .filter(([, list]) => list.some((f) => f === `dep:${key}` || f === key || f.startsWith(`${key}/`)))
        .map(([feature]) => feature)
        .filter((f) => !moduleOnly.has(f));

      if (!d.optional) return [`${name} depends on ${d.name}, not optional`];

      return outside.length > 0
        ? [`${name}: ${d.name} enabled by the feature(s) ${outside.join(', ')}, not a module's`]
        : [];
    });
  // Its whole tree, every other feature on, every target
  const features = Object.keys(pkg.features).filter((f) => !moduleOnly.has(f));
  const featureArgs = features.length > 0 ? ['--features', features.join(',')] : [];
  const tree = await $`cargo tree -q -p ${name} -e normal,build --target all --prefix none ${featureArgs}`
    .cwd(root)
    .quiet()
    .text();
  const reached = [...new Set(tree.split('\n').map((line) => line.split(' ')[0] ?? ''))]
    .filter((dep) => FORBIDDEN.test(dep))
    .map((dep) => `${name} reaches ${dep} (\`cargo tree -p ${name} -i ${dep}\` says through what)`);

  return [...declared, ...reached];
};

/** What is wrong with a backend: wgpu or another backend in its tree */
const backendProblemsOf = async (name: string): Promise<string[]> => {
  const tree = await $`cargo tree -q -p ${name} -e normal,build --target all --prefix none`.cwd(root).quiet().text();

  return [...new Set(tree.split('\n').map((line) => line.split(' ')[0] ?? ''))]
    .filter((dep) => OTHER_BACKENDS.test(dep))
    .map((dep) => `${name} reaches ${dep}: a backend stands on its own API (\`cargo tree -p ${name} -i ${dep}\`)`);
};

/** What is wrong with a crate without GPU: a GPU or a renderer in its tree */
const gpuProblemsOf = async (name: string): Promise<string[]> => {
  const tree = await $`cargo tree -q -p ${name} -e normal,build --target all --prefix none`.cwd(root).quiet().text();

  return [...new Set(tree.split('\n').map((line) => line.split(' ')[0] ?? ''))]
    .filter((dep) => GPU.test(dep))
    .map(
      (dep) => `${name} reaches ${dep}: the engine drives the renderers, not one (\`cargo tree -p ${name} -i ${dep}\`)`,
    );
};

const found = [
  ...(await Promise.all(PURE.map(problemsOf))).flat(),
  ...(await Promise.all(BACKENDS.map(backendProblemsOf))).flat(),
  ...(await Promise.all(GPU_FREE.map(gpuProblemsOf))).flat(),
];

if (found.length > 0) {
  console.error(
    `The dependency rule (docs/architecture.md, "The pattern"): the pure crates depend on no GPU and no browser\n  ${found.join('\n  ')}`,
  );
  process.exit(1);
}
console.log(
  `dependency rule: ${PURE.join(', ')} free of the GPU and the browser (but their modules' features); ${GPU_FREE.join(', ')} free of the GPU; ${BACKENDS.join(', ')} free of wgpu`,
);
