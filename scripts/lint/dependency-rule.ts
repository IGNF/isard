/**
 * The dependency rule (docs/architecture.md, "The pattern"), checked in `bun run lint`: the pure crates (the domain's,
 * the core, the formats') depend on no GPU and no browser. Neither wgpu, naga, web-sys, js-sys nor wasm-bindgen in their
 * dependencies, but optional ones behind the features that build the former base's WebAssembly modules (`module`,
 * `js`; the target's crates have none, their module is a crate of `bindings/`); none of the engine's or the command
 * line's crates. Each pure crate's tree is read by `cargo tree` with every feature but those, for every target. The
 * backends besides wgpu (`isard-metal`, and `isard-rhi`'s `metal` feature) never reach wgpu: the second renderer proves
 * the scene stands without it (#529); `isard-rhi` without a backend's feature is the interface alone, no GPU API in its
 * tree. And no crate of `crates/` (the target architecture) nor of `bindings/` (its WebAssembly modules) depends on
 * one of `legacy/` (the former base, frozen): the target is rebuilt from the decisions, not on the code it replaces,
 * so that `legacy/` can be deleted once ported (the reverse, `legacy/` on `crates/`, is allowed; `apps/` and
 * `packages/` may use both).
 *
 *   bun scripts/lint/dependency-rule.ts
 */

import { join, relative } from 'node:path';
import { $ } from 'bun';

const root = join(import.meta.dir, '../..');

/** The crates without GPU, browser or I/O: the domain's, the core, the scene (its layers, drawn by any backend) */
const PURE = [
  'isard-geodesy',
  'isard-map',
  'isard-layers',
  'isard-services',
  'isard-graphic-engine',
  'isard-core',
  'isard-scene',
  'isard-tiles3d',
  'isard-lidar',
  'isard-weather',
];
/** What they never depend on, but through the features below */
const FORBIDDEN =
  /^(wgpu(-.*)?|naga|web-sys|js-sys|wasm-bindgen(-.*)?|isard-wgpu|isard-metal|isard-tools|isard-native)$/;
/**
 * The backends other than wgpu, each on its own API (#529: isard is not tied to one): never wgpu nor another
 * backend, so that what they draw proves the scene needs nothing of them
 */
const BACKENDS = ['isard-metal'];
/** The GPU interface: without a feature, no GPU API in its tree; with `metal` alone, no wgpu (`OTHER_BACKENDS`) */
const RHI = 'isard-rhi';
const GPU_API = /^(wgpu(-.*)?|naga|objc2(-.*)?|web-sys|js-sys|wasm-bindgen(-.*)?)$/;
const OTHER_BACKENDS = /^(wgpu(-.*)?|isard-wgpu)$/;
/** The engine both renderers drive: no GPU (its host may be a browser's: `host::web`) */
const GPU_FREE = ['isard-engine'];
const GPU = /^(wgpu(-.*)?|naga|isard-wgpu|isard-metal)$/;
/** The features that build a crate's module for the browser: they may bring wasm-bindgen and js-sys */
const MODULE_FEATURES = new Set(['module', 'js']);

interface Package {
  name: string;
  manifest_path: string;
  features: Record<string, string[]>;
  dependencies: { name: string; optional: boolean; rename?: string | null; path?: string; kind?: string | null }[];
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
  // Its own dependencies: a forbidden one optional, enabled by a module's features only; its tests' may be any (the
  // WGSL validated as WebGPU and Metal take it), as its tree below
  const declared = pkg.dependencies
    .filter((d) => d.kind !== 'dev' && FORBIDDEN.test(d.name))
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

/** What is wrong with the GPU interface: a GPU API without a backend's feature, wgpu with Metal's alone */
const rhiProblems = async (): Promise<string[]> => {
  const reached = async (features: string[]) => {
    const featureArgs = features.length > 0 ? ['--features', features.join(',')] : [];
    const tree = await $`cargo tree -q -p ${RHI} -e normal,build --target all --prefix none ${featureArgs}`
      .cwd(root)
      .quiet()
      .text();

    return [...new Set(tree.split('\n').map((line) => line.split(' ')[0] ?? ''))];
  };
  const bare = (await reached([]))
    .filter((dep) => GPU_API.test(dep))
    .map((dep) => `${RHI} without a backend's feature reaches ${dep}: the interface alone uses no GPU API`);
  const metal = (await reached(['metal']))
    .filter((dep) => OTHER_BACKENDS.test(dep))
    .map((dep) => `${RHI} with \`metal\` reaches ${dep}: the Metal backend stands on its own API`);

  return [...bare, ...metal];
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

/** Where a path lies from the root, `/`-separated */
const fromRoot = (path: string) => relative(root, path).split('\\').join('/');

/**
 * The target's crates leaning on the former base: a dependency of any kind (dev and build ones too) by path. The
 * WebAssembly modules' crates of `bindings/` are the target's entry points: they too wrap only `crates/`
 */
const legacyProblems = metadata.packages
  .filter((pkg) => ['crates/', 'bindings/'].some((top) => fromRoot(pkg.manifest_path).startsWith(top)))
  .flatMap((pkg) =>
    pkg.dependencies
      .filter((d) => d.path !== undefined && fromRoot(d.path).startsWith('legacy/'))
      .map(
        (d) =>
          `${pkg.name} (${fromRoot(pkg.manifest_path)}) depends on ${d.name} (${fromRoot(d.path ?? '')}): ` +
          'a crate of crates/ or bindings/ never depends on legacy/, the former base it replaces (port the notion instead, ' +
          'skill port-to-the-target)',
      ),
  );

/**
 * The target's three levels, one folder each in `crates/` (docs/contribute/target.md): the domain says what to show,
 * the technique how to draw or compute without knowing what a map is, the systems touch the outside. A level depends
 * only on the levels below it, and on its own: the domain on everything, the technique on the systems, the systems on
 * nothing of `crates/`
 */
const LEVELS = ['domain', 'technique', 'systems'];

/** The level of a path under `crates/`, undefined elsewhere */
const levelOf = (path: string): string | undefined => {
  const [top, level] = fromRoot(path).split('/');

  return top === 'crates' ? level : undefined;
};

/** The target's crates outside a level's folder, or depending on a level above their own */
const levelProblems = metadata.packages
  .filter((pkg) => levelOf(pkg.manifest_path) !== undefined)
  .flatMap((pkg) => {
    const level = levelOf(pkg.manifest_path) ?? '';
    const rank = LEVELS.indexOf(level);

    if (rank < 0) {
      return [
        `${pkg.name} (${fromRoot(pkg.manifest_path)}) is outside the levels: a crate of crates/ lives in ` +
          `crates/${LEVELS.join('/, crates/')}/ (skill place-the-code)`,
      ];
    }

    return pkg.dependencies
      .filter((d) => d.path !== undefined && LEVELS.indexOf(levelOf(d.path) ?? '') >= 0)
      .filter((d) => LEVELS.indexOf(levelOf(d.path ?? '') ?? '') < rank)
      .map(
        (d) =>
          `${pkg.name} (${level}) depends on ${d.name} (${levelOf(d.path ?? '')}): a level depends only on those ` +
          'below it, domain → technique → systems (pass a value down instead, skill place-the-code)',
      );
  });

/**
 * The browser in the target's crates: the crates of `crates/` are pure libraries, but `isard-system`, whose `web`
 * feature is the browser's side of the ports, and `isard-rhi`, whose `wgpu` feature is WebGPU in the browser
 * (docs/contribute/target.md: `js_sys` and `web_sys` only in `isard-system::web` and the RHI's backends). Checked by
 * folder, every crate of `crates/` with every feature, those two without that feature: wasm-bindgen, web-sys and js-sys
 * nowhere in their trees, and declared by those two only optional, behind that feature
 */
const BROWSER = /^(web-sys|js-sys|wasm-bindgen(-.*)?)$/;
const SYSTEM = { name: 'isard-system', feature: 'web' };
const BROWSER_FEATURES: Record<string, string> = { [SYSTEM.name]: SYSTEM.feature, [RHI]: 'wgpu' };

const browserProblemsOf = async (pkg: Package): Promise<string[]> => {
  const allowedFeature = BROWSER_FEATURES[pkg.name];
  const declared = pkg.dependencies
    .filter((d) => BROWSER.test(d.name))
    .filter((d) => {
      const key = d.rename ?? d.name;
      const enabling = Object.entries(pkg.features)
        .filter(([, list]) => list.some((f) => f === `dep:${key}` || f === key || f.startsWith(`${key}/`)))
        .map(([feature]) => feature);

      return !(allowedFeature !== undefined && d.optional && enabling.every((f) => f === allowedFeature));
    })
    .map(
      (d) =>
        `${pkg.name} depends on ${d.name}: in crates/, the browser only optional, behind isard-system's ` +
        `\`${SYSTEM.feature}\` or ${RHI}'s \`wgpu\` feature`,
    );
  const features = Object.keys(pkg.features).filter((f) => f !== BROWSER_FEATURES[pkg.name]);
  const featureArgs = features.length > 0 ? ['--features', features.join(',')] : [];
  const tree = await $`cargo tree -q -p ${pkg.name} -e normal,build --target all --prefix none ${featureArgs}`
    .cwd(root)
    .quiet()
    .text();
  const reached = [...new Set(tree.split('\n').map((line) => line.split(' ')[0] ?? ''))]
    .filter((dep) => BROWSER.test(dep))
    .map((dep) => `${pkg.name} reaches ${dep} (\`cargo tree -p ${pkg.name} -i ${dep}\` says through what)`);

  return [...declared, ...reached];
};

const browserProblems = (
  await Promise.all(
    metadata.packages.filter((pkg) => fromRoot(pkg.manifest_path).startsWith('crates/')).map(browserProblemsOf),
  )
).flat();

const found = [
  ...legacyProblems,
  ...levelProblems,
  ...browserProblems,
  ...(await Promise.all(PURE.map(problemsOf))).flat(),
  ...(await Promise.all(BACKENDS.map(backendProblemsOf))).flat(),
  ...(await rhiProblems()),
  ...(await Promise.all(GPU_FREE.map(gpuProblemsOf))).flat(),
];

if (found.length > 0) {
  console.error(
    `The dependency rule (docs/architecture.md, "The pattern"): the pure crates depend on no GPU and no browser, ` +
      `the target's crates on nothing of legacy/ and only on their level or those below\n  ${found.join('\n  ')}`,
  );
  process.exit(1);
}
console.log(
  `dependency rule: ${PURE.join(', ')} free of the GPU and the browser (but their modules' features); ${GPU_FREE.join(', ')} free of the GPU; ${BACKENDS.join(', ')} and ${RHI}'s \`metal\` free of wgpu, ${RHI} alone free of any GPU API; crates/ and bindings/ free of legacy/, each level on those below it; the browser in crates/ only behind isard-system's \`web\` and ${RHI}'s \`wgpu\` features`,
);
