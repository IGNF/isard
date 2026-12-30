/**
 * What each example calls, for its page of the documentation (`docs/examples/calls.json`, read by `ExampleCalls.vue`):
 * the isard functions its script calls, the WebAssembly modules and workers it loads, the services its data comes
 * from, and the code of other libraries it runs (downloaded at run time or bundled). Each example is opened in Chrome
 * and left to load; what a script calls only later (a point cloud once zoomed in) comes from its source.
 *
 *   bun run build && bun run docs:calls          every example (a few minutes; the network needed)
 *   bun run docs:calls ifc lidar-hd              some, the others kept as they are
 *
 * An example whose page does not load keeps its record, and the script exits 1.
 *
 * Chrome: CHROME_PATH, else the installed one (`chrome.ts`). Behind a proxy, `https_proxy`.
 */
import { existsSync, readdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import puppeteer, { type Target } from 'puppeteer-core';
import { readArgs } from '../shared/args.ts';
import { gpuFlags, proxyFlags, systemChrome } from '../shared/chrome.ts';
import { serveFiles } from '../shared/server.ts';

const root = join(import.meta.dir, '../..');
const out = join(root, 'docs/examples/calls.json');
const { named } = readArgs();
const all = readdirSync(join(root, 'examples'))
  .filter((d) => !d.startsWith('zz-') && existsSync(join(root, 'examples', d, 'main.ts')))
  .sort();
const slugs = named.length ? named : all;
/** Left to load and settle */
const LOAD_MS = 10_000;

/** What the documentation shows of an example */
interface Calls {
  /** The isard functions its script calls (the map's methods, the functions imported from isard) */
  api: string[];
  /** The page's engine module, and each worker the modules it runs */
  page: string[];
  workers: Record<string, string[]>;
  /** The services its data comes from, by name */
  services: string[];
  /** Other libraries' code it runs: downloaded at run time, or bundled with the script */
  libraries: { name: string; how: 'downloaded' | 'bundled' }[];
}

/** The services by host; another host is shown as it is */
const SERVICES: [RegExp, string][] = [
  [/^data\.geopf\.fr$/, 'Géoplateforme (IGN)'],
  [/\.ovh\.net$/, 'Géoplateforme storage (IGN)'],
  [/^tiles\.openfreemap\.org$/, 'OpenFreeMap'],
  [/^raw\.githubusercontent\.com$/, 'GitHub (sample files)'],
  [/^cdn\.jsdelivr\.net$/, 'jsDelivr (isard-data)'],
  [/^trek\.nasa\.gov$/, 'NASA Trek'],
  [/^sentinel-cogs\./, 'Sentinel-2 on AWS'],
  [/opentopography/, 'OpenTopography'],
  [/^s3\.amazonaws\.com$|\.amazonaws\.com$/, 'Amazon S3'],
  [/wasabisys\.com$/, 'Wasabi storage'],
  [/^panoramax\.ign\.fr$/, 'Panoramax (IGN)'],
  [/^panoramax\.openstreetmap\.fr$/, 'Panoramax (OpenStreetMap France)'],
  [/^panoramax/, 'Panoramax'],
  [/itowns-project\.org$/, 'iTowns samples'],
  [/lillemetropole\.fr$/, 'Métropole Européenne de Lille'],
  [/^ogc-api\.nrw\.de$/, 'Geobasis NRW (OGC APIs)'],
  [/cubewerx\.com$/, 'CubeWerx (OGC API demo)'],
];

/** The libraries by the URL of their code */
const LIBRARIES: [RegExp, (m: RegExpExecArray) => string][] = [[/\/npm\/web-ifc@([^/]+)\//, (m) => `web-ifc ${m[1]}`]];

/** The modules each function needs, when the example calls it only later */
const IMPLIED: [RegExp, string][] = [
  [/^addPointCloud$/, 'isard_points'],
  [/^(addTiles3d|addModels)$/, 'isard_tiles3d'],
  [/^addSplats$/, 'isard_sog'],
  [/^vectors$/, 'isard_vector_tiles'],
  [/^(readGrids|addStreetWind)$/, 'isard_grid'],
];

/** Where each module runs */
const WORKER: Record<string, string> = {
  isard_points: 'decoding',
  isard_tiles3d: 'decoding',
  isard_sog: 'decoding',
  isard_draco: 'decoding',
  isard_ktx2: 'decoding',
  isard_collada: 'decoding',
  isard_ifc: 'decoding',
  isard_vector_tiles: 'decoding',
  isard_regrid: 'decoding',
  isard_grid: 'decoding',
};

/** The functions that load something: a layer, a source, a file, a module; and the report, what its example shows (the
 * others left out of the diagram) */
const LOADING =
  /^(GeoMap\.create|add(?!Control$|EventListener$)[A-Z]\w*|vectorTiles|vectors|setTerrain|followWfs|readGrids|lidarHdFiles|vpcFiles|report|play)$/;

/** The isard functions a script calls that load something: the map's methods, `vectors()`, and what it imports from
 * isard */
const api = (source: string) => {
  const methods = [...source.matchAll(/\bmap\.(\w+)(?:<[^>()]*>)?\(/g)].map((m) => m[1] ?? '');
  const vectors = /\.vectors\(/.test(source) ? ['vectors'] : [];
  const imported = [...source.matchAll(/import \{([^}]*)\} from 'isard[^']*'/g)].flatMap((m) =>
    (m[1] ?? '')
      .split(',')
      .map((n) => n.trim().split(/\s+as\s+/)[0] ?? '')
      .filter((n) => /^[a-z]\w*$/.test(n)),
  );
  const create = /GeoMap\.create\(/.test(source) ? ['GeoMap.create'] : [];

  return [...new Set([...create, ...methods, ...vectors, ...imported])].filter((n) => LOADING.test(n));
};

/** The libraries a script imports besides isard: bundled with it */
const bundled = (source: string) =>
  [...source.matchAll(/from '([^'.][^']*)'/g)]
    .map((m) => (m[1] ?? '').split('/')[0] ?? '')
    .filter((name) => name !== '' && name !== 'isard');

// The repository's files: the examples at /examples/
const { origin, stop } = serveFiles(root);
const browser = await puppeteer.launch({
  executablePath: systemChrome(),
  args: ['--no-sandbox', ...gpuFlags(undefined), '--ignore-gpu-blocklist', ...proxyFlags()],
  defaultViewport: { width: 1024, height: 640, deviceScaleFactor: 1 },
});

/** An example opened and left to load: the modules, workers, hosts and code it asked for; undefined when its page did
 * not load */
const observe = async (slug: string) => {
  const page = await browser.newPage();
  const modules = new Set<string>();
  const workers = new Set<string>();
  const hosts = new Set<string>();
  const code = new Set<string>();
  const seen = (url: string) => {
    const u = new URL(url);
    const file = u.pathname.split('/').pop() ?? '';

    if (!u.hostname) {
      return;
    }
    if (u.hostname === '127.0.0.1') {
      const module = /^(isard_\w+)_bg\.wasm$/.exec(file)?.[1];

      if (module) modules.add(module);
      return;
    }
    if (/\.(m?js|wasm)$/.test(u.pathname)) code.add(url);
    else hosts.add(u.hostname);
  };
  // The workers' requests too, in their own targets
  const attach = async (target: Target) => {
    const name = target.url().split('/').pop() ?? '';

    // A module worker comes as a target of type 'other'
    if (!name.endsWith('.worker.js')) {
      return;
    }
    workers.add(name.replace('.worker.js', ''));
    const cdp = await target.createCDPSession().catch(() => undefined);

    cdp?.on('Network.requestWillBeSent', (e: { request: { url: string } }) => seen(e.request.url));
    await cdp?.send('Network.enable').catch(() => {});
  };

  browser.on('targetcreated', attach);
  page.on('request', (r) => seen(r.url()));
  const failure = await page.goto(`${origin}/examples/${slug}/`).then(
    (response) => (response?.ok() ? undefined : `HTTP ${response?.status()}`),
    (error: unknown) => String(error),
  );
  await new Promise((r) => setTimeout(r, LOAD_MS));
  browser.off('targetcreated', attach);
  await page.close();
  if (failure) {
    console.error(`${slug}: page not loaded (${failure}), its record kept as it was`);
    process.exitCode = 1;

    return undefined;
  }

  return { modules, workers, hosts, code };
};

const calls: Record<string, Calls> = existsSync(out) ? JSON.parse(readFileSync(out, 'utf8')) : {};

// One example at a time: the workers created are the page's
for (const slug of slugs) {
  // An example whose versions share what they draw has it in scene.ts, beside its script
  const source = ['main.ts', 'scene.ts']
    .map((file) => join(root, 'examples', slug, file))
    .filter((file) => existsSync(file))
    .map((file) => readFileSync(file, 'utf8'))
    .join('\n');
  const functions = api(source);
  const seen = await observe(slug);

  if (!seen) continue;

  const modules = new Set([
    ...seen.modules,
    ...IMPLIED.filter(([f]) => functions.some((n) => f.test(n))).map(([, m]) => m),
  ]);
  const workers: Record<string, string[]> = {};

  [...modules].forEach((module) => {
    const worker = WORKER[module];

    if (worker) workers[worker] = [...(workers[worker] ?? []), module].sort();
  });
  // A worker running none of the modules (the basemap's vector tiles cut and styled)
  seen.workers.forEach((worker) => {
    const name = worker === 'decoder' ? 'decoding' : worker;

    workers[name] ??= [];
  });

  const downloaded = [...seen.code].flatMap((url) =>
    LIBRARIES.flatMap(([pattern, name]) => {
      const m = pattern.exec(url);

      return m ? [name(m)] : [];
    }),
  );

  calls[slug] = {
    api: functions,
    page: [...modules].filter((m) => !WORKER[m]).sort(),
    workers: Object.fromEntries(Object.entries(workers).sort()),
    services: [...new Set([...seen.hosts].map((host) => SERVICES.find(([p]) => p.test(host))?.[1] ?? host))].sort(),
    libraries: [
      ...[...new Set(downloaded)].map((name) => ({ name, how: 'downloaded' as const })),
      ...[...new Set(bundled(source))].map((name) => ({ name, how: 'bundled' as const })),
    ],
  };
  console.log(`${slug}: ${calls[slug].libraries.map((l) => l.name).join(', ') || 'isard alone'}`);
}

writeFileSync(
  out,
  `${JSON.stringify(Object.fromEntries(Object.entries(calls).sort(([a], [b]) => a.localeCompare(b))), null, 2)}\n`,
);
// As the repository formats JSON
Bun.spawnSync(['bunx', 'biome', 'format', '--write', out]);
await browser.close();
stop();
