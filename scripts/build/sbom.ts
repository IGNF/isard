/**
 * The software bill of materials of a release (CycloneDX 1.5, JSON), for the audit of a closed network: what each
 * package ships and what it was built from. The npm package (`isard`) has no dependency of
 * its own (React and three.js are its peers, the application's); `isard`'s WebAssembly modules are
 * compiled from the crates listed here, each one with the modules it is in (`cargo tree`, for wasm32, the features of
 * the build); `isard-map` (Python) takes its dependencies from PyPI (its lock file's, the `geo` extra optional). Run by
 * the Release workflow, the file attached to the version's GitHub release.
 *
 *   bun scripts/build/sbom.ts [out.cdx.json]       default isard-<version>.cdx.json
 */
import { readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { $ } from 'bun';

const root = join(import.meta.dir, '../..');
const version: string = JSON.parse(readFileSync(join(root, 'packages/typescript/package.json'), 'utf8')).version;
const out = process.argv[2] ?? `isard-${version}.cdx.json`;

$.cwd(root);

/** The WebAssembly modules and the crate each is built from, with its features (`scripts/build/build.ts`) */
const MODULES: [module: string, crate: string, features: string][] = [
  ['isard_webgpu_bg.wasm', 'isard-bindings-engine', ''],
  ['isard_points_bg.wasm', 'isard-bindings-points', ''],
  ['isard_potree_bg.wasm', 'isard-bindings-potree', ''],
  ['isard_tiles3d_bg.wasm', 'isard-bindings-tiles3d', ''],
  ['isard_sog_bg.wasm', 'isard-bindings-sog', ''],
  ['isard_draco_bg.wasm', 'isard-bindings-draco', ''],
  ['isard_ktx2_bg.wasm', 'isard-bindings-ktx2', ''],
  ['isard_collada_bg.wasm', 'isard-bindings-collada', ''],
  ['isard_ifc_bg.wasm', 'isard-bindings-ifc', ''],
  ['isard_vector_tiles_bg.wasm', 'isard-bindings-vector-tiles', ''],
  ['isard_archives_bg.wasm', 'isard-bindings-archives', ''],
  ['isard_nitf_bg.wasm', 'isard-bindings-nitf', ''],
  ['isard_military_symbols_bg.wasm', 'isard-bindings-military-symbols', ''],
  ['isard_regrid_bg.wasm', 'isard-bindings-regrid', ''],
  ['isard_grid_bg.wasm', 'isard-bindings-fields', ''],
  ['isard_coordinate_grids_bg.wasm', 'isard-bindings-coordinate-grids', ''],
  ['isard_report_bg.wasm', 'isard-bindings-report', ''],
  ['isard_services_bg.wasm', 'isard-bindings-services', ''],
  // Embedded in the package's JavaScript (`EMBEDDED` in scripts/build/build.ts)
  ['isard_geodesy_bg.wasm', 'isard-bindings-geodesy', ''],
  ['isard_geodesy_texts_bg.wasm', 'isard-bindings-geodesy-texts', ''],
  ['isard_features_bg.wasm', 'isard-bindings-features', ''],
  ['isard_map_bg.wasm', 'isard-bindings-map', ''],
  ['isard_imagery_bg.wasm', 'isard-bindings-imagery', ''],
  ['isard_panoramax_bg.wasm', 'isard-bindings-panoramax', ''],
  ['isard_defense_bg.wasm', 'isard-bindings-defense', ''],
];

interface Component {
  type: 'library';
  'bom-ref': string;
  name: string;
  version: string;
  purl: string;
  scope?: 'optional';
  licenses?: { expression: string }[];
  properties: { name: string; value: string }[];
}

const components = new Map<string, Component>();

const add = (purl: string, name: string, at: string, license: string | undefined, property: [string, string]) => {
  const known = components.get(purl);

  if (known) {
    if (!known.properties.some(({ name: n, value }) => n === property[0] && value === property[1])) {
      known.properties.push({ name: property[0], value: property[1] });
    }

    return known;
  }

  const component: Component = {
    type: 'library',
    'bom-ref': purl,
    name,
    version: at,
    purl,
    ...(license ? { licenses: [{ expression: license }] } : {}),
    properties: [{ name: property[0], value: property[1] }],
  };

  components.set(purl, component);

  return component;
};

/** A licence as an SPDX expression: cargo's older `A/B` is `A OR B` */
const spdx = (license: string): string =>
  license
    .split('/')
    .map((l) => l.trim())
    .join(' OR ');

// The crates of each module: `name vX.Y.Z[ (proc-macro)| (path)| (*)]|license`; a procedural macro runs at the build,
// it is not in the module
for (const [module, crate, features] of MODULES) {
  const tree =
    await $`cargo tree -p ${crate} --target wasm32-unknown-unknown -e normal --prefix none --format ${'{p}|{l}'} ${features ? ['--features', features] : []}`.text();

  tree
    .split('\n')
    .filter(Boolean)
    .forEach((line) => {
      const [spec = '', license] = line.split('|');
      const match = /^(\S+) v(\S+)/.exec(spec);

      if (!match?.[1] || !match[2] || spec.includes('(proc-macro)')) return;
      add(`pkg:cargo/${match[1]}@${match[2]}`, match[1], match[2], license?.trim() ? spdx(license.trim()) : undefined, [
        'isard:module',
        module,
      ]);
    });
}

/** The Python package's lock: its packages, their dependencies */
interface UvPackage {
  name: string;
  version?: string;
  dependencies?: { name: string }[];
  'optional-dependencies'?: Record<string, { name: string }[]>;
}

const lock = Bun.TOML.parse(readFileSync(join(root, 'packages/python/uv.lock'), 'utf8')) as { package: UvPackage[] };
const byName = new Map(lock.package.map((p) => [p.name, p]));
const python = byName.get('isard-map');

/** The packages `names` need, them included */
const closure = (names: string[], seen = new Set<string>()): Set<string> => {
  names.forEach((name) => {
    if (seen.has(name)) return;
    seen.add(name);
    closure(
      (byName.get(name)?.dependencies ?? []).map((d) => d.name),
      seen,
    );
  });

  return seen;
};

const required = closure((python?.dependencies ?? []).map((d) => d.name));
const optional = closure(Object.values(python?.['optional-dependencies'] ?? {}).flatMap((ds) => ds.map((d) => d.name)));

[...required, ...[...optional].filter((name) => !required.has(name))].forEach((name) => {
  const p = byName.get(name);

  if (!p?.version) return;

  const component = add(`pkg:pypi/${name}@${p.version}`, name, p.version, undefined, ['isard:package', 'isard-map']);

  if (!required.has(name)) component.scope = 'optional';
});

const bom = {
  bomFormat: 'CycloneDX',
  specVersion: '1.5',
  serialNumber: `urn:uuid:${crypto.randomUUID()}`,
  version: 1,
  metadata: {
    timestamp: new Date().toISOString(),
    tools: { components: [{ type: 'application', name: 'isard scripts/build/sbom.ts' }] },
    component: {
      type: 'library',
      'bom-ref': `pkg:npm/isard@${version}`,
      name: 'isard',
      version,
      purl: `pkg:npm/isard@${version}`,
      licenses: [{ license: { id: 'MIT' } }],
    },
  },
  components: [...components.values()].sort((a, b) => a.purl.localeCompare(b.purl)),
};

writeFileSync(out, `${JSON.stringify(bom, null, 2)}\n`);
console.log(
  `${out}: ${components.size} components (${[...components.values()].filter((c) => c.purl.startsWith('pkg:cargo')).length} crates, ${required.size} Python packages, ${optional.size} optional)`,
);
