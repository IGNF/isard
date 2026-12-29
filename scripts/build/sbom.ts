/**
 * The software bill of materials of a release (CycloneDX 1.5, JSON), for the audit of a closed network: what each
 * package ships and what it was built from. The npm package (`isard`) needs none but its own command line, optional
 * (`isard-cli-*`, a package per platform; React and three.js are its peers, the application's). Its WebAssembly modules
 * (`modules.ts`) and the command line (`isard-tools`) are compiled from the crates listed here, each one with the
 * modules and the packages it is in (`cargo tree`, for wasm32 and for each platform); `isard-map` (Python) takes its dependencies from PyPI (its lock file's, the `geo` extra optional). Run by
 * the Release workflow, the file attached to the version's GitHub release.
 *
 *   bun scripts/build/sbom.ts [out.cdx.json]       default isard-<version>.cdx.json
 */
import { readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { $ } from 'bun';
import { MODULES } from './modules.ts';

const root = join(import.meta.dir, '../..');
const version: string = JSON.parse(readFileSync(join(root, 'packages/typescript/package.json'), 'utf8')).version;
const out = process.argv[2] ?? `isard-${version}.cdx.json`;

$.cwd(root);

/** The command line's packages and the target each is compiled for, as the Release workflow builds them */
const CLI = [
  ...readFileSync(join(root, '.github/workflows/release.yml'), 'utf8').matchAll(
    /package: (isard-cli-[\w-]+), runner: [\w.-]+, target: ([\w-]+)/g,
  ),
].map(([, name = '', target = '']) => ({ name, target }));

if (CLI.length === 0) throw new Error('release.yml: no isard-cli-* package found, its crates would be left out');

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

/** The crates `crate` is compiled from for `target`, each marked with `property`. A line of the tree:
 * `name vX.Y.Z[ (proc-macro)| (path)| (*)]|license`; a procedural macro runs at the build, it is not in what ships */
const addCrates = async (crate: string, target: string, property: [string, string]) => {
  const tree = await $`cargo tree -p ${crate} --target ${target} -e normal --prefix none --format ${'{p}|{l}'}`.text();

  tree
    .split('\n')
    .filter(Boolean)
    .forEach((line) => {
      const [spec = '', license] = line.split('|');
      const match = /^(\S+) v(\S+)/.exec(spec);

      if (!match?.[1] || !match[2] || spec.includes('(proc-macro)')) return;
      add(
        `pkg:cargo/${match[1]}@${match[2]}`,
        match[1],
        match[2],
        license?.trim() ? spdx(license.trim()) : undefined,
        property,
      );
    });
};

for (const { name, crate } of MODULES) {
  await addCrates(crate.replaceAll('_', '-'), 'wasm32-unknown-unknown', ['isard:module', `${name}_bg.wasm`]);
}
for (const { name, target } of CLI) await addCrates('isard-tools', target, ['isard:package', name]);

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
