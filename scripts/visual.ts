/**
 * Visual regression tests of the examples and the viewer: each built example (`bun run build` first) is opened in headless Chrome
 * (SwiftShader, 640×400), every network request answered from recorded fixtures (tests/visual/fixtures), and the map
 * canvas compared with tests/visual/baseline/<name>.png (pixelmatch). Diffs go to tests/visual/out. A request without
 * fixture is answered 404 and reported, without failing: how many tiles past the screen edge a map asks for depends on
 * timing (an example that starts a little earlier asks for one more), only the pixels decide.
 *
 *   bun run test:visual                 compare every example
 *   bun run test:visual basic globe     only these (an example and its views: mars, mars-olympus-mons)
 *   bun run test:visual --record        fetch the real URLs once and store them as fixtures (rewrites the set)
 *   bun run test:visual --update        rewrite the baselines
 *   bun run test:visual --shard=2/3     the second third of them (the CI draws them on five runners at once)
 *
 * Each example's Python, React Native and web component versions are drawn too (`<name>.python`, `<name>.react-native`,
 * `<name>.element`) and compared with the TypeScript version's baseline: the five versions of an example draw the same
 * map, one that drifts fails. The
 * Python version is its script's state (`snapshot.py --out`, its WFS answered from the fixtures; uv needed: without it
 * they are left out) replayed by the
 * notebook widget's script, the React Native one its app on React Native for Web; isard comes from the local build
 * where they load it from jsDelivr.
 *
 * Chrome: chrome-headless-shell at `TEST_CHROME`, downloaded once (`chrome.ts`), or CHROME_PATH. Requests are
 * intercepted with the Fetch domain of the BROWSER target: it sees the requests of the page's workers too (tiles,
 * glyphs, sprites are fetched in workers), which puppeteer's page.setRequestInterception does not.
 */
import { createHash } from 'node:crypto';
import { existsSync, mkdirSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { join, normalize } from 'node:path';
import pixelmatch from 'pixelmatch';
import { PNG } from 'pngjs';
import puppeteer, { type CDPSession, type Protocol } from 'puppeteer-core';
import { ALLOWED as CLOSED_NETWORK } from '../examples/shared/closed-network.ts';
import { testChrome } from './chrome.ts';

const root = join(import.meta.dir, '..');
const dir = join(root, 'tests/visual');
const fixtures = join(dir, 'fixtures');
const baselines = join(dir, 'baseline');
const out = join(dir, 'out');
const manifestPath = join(fixtures, 'manifest.json');

const args = process.argv.slice(2);
const record = args.includes('--record');
const update = args.includes('--update') || record;
const only = args.filter((a) => !a.startsWith('--'));
/** `--shard=i/n`: the i-th of n parts of the examples (every n-th one, from the i-th) */
const [shard, shards] = (/^--shard=(\d+)\/(\d+)$/.exec(args.find((a) => a.startsWith('--shard=')) ?? '') ?? [])
  .slice(1)
  .map(Number);

const WIDTH = 640;
const HEIGHT = 400;
/** pixelmatch's color threshold, and the share of differing pixels that fails */
const THRESHOLD = 0.1;
const MAX_DIFF = 0.005;
/** Quiet network this long (and no frame asked for) means the map is done */
const QUIET_MS = 1500;
/** A poll of the page answered later than this: its main thread was busy */
const BUSY_MS = 500;
const TIMEOUT_MS = 90_000;
/** A worker job unanswered this long no longer counts as activity */
const WORKER_JOB_MS = 10_000;

/**
 * Examples whose clock is frozen: the globe turns a few degrees a second from performance.now and the rAF timestamps
 * (examples/globe/main.ts), the models' clips on the page's time step by those timestamps (the morphing cube of
 * examples/models). Both are pinned, so nothing moves; they still ask for a frame every frame, so they are done when
 * the network is quiet (no frame check). The engine's own clock (fades, upload budgets) is Date.now, untouched.
 */
const FROZEN = new Set(['globe', 'models']);

/**
 * Examples opened with `?still`: their animation drawn at a fixed time and no frame asked for it (the three.js scene,
 * examples/threejs/main.ts), so they are done once idle like the others, their labels placed
 */
const STILL = new Set(['threejs', 'wind', 'wind-france', 'wind-streets']);

/**
 * Views of an example opened at another camera or state (the `#view` of its URL), run with it: the pitched views over
 * the relief of the Moon and Mars, a radar's coverage volume, the vector basemaps' rivers drawn as geometry (`vectors()`), flat and over the relief
 * with no basemap
 */
const VIEWS: Record<string, [example: string, view: string]> = {
  'moon-tycho': ['moon', 'tycho'],
  'mars-olympus-mons': ['mars', 'olympus-mons'],
  'coverage-volume': ['coverage', 'volume'],
  'mars-valles-marineris': ['mars', 'valles-marineris'],
  'vector-geometry': ['vector', 'geometry'],
  'vector-relief': ['vector', 'relief'],
};

/**
 * Examples opened with a query: the point cloud with a small point budget (its fixtures, LAZ chunks of the Île de la
 * Cité, stay a few MB)
 */
const QUERIES: Record<string, string> = { pointcloud: '?budget=250000' };
/** Examples on a closed network: the origins their requests may go to besides their page's, any other failing them
 * (refused by isard, a request never reaches the browser's network) */
const CLOSED: Record<string, readonly string[]> = {
  'closed-network': CLOSED_NETWORK,
};

/** Smaller viewports where the data is heavy (the fixtures stay small): terrain and hillshade under a pitched camera */
const VIEWPORTS: Record<string, [number, number]> = {
  relief: [320, 200],
  polar: [320, 200],
  'ogc-grid': [480, 300],
  dted: [320, 200],
  airspace: [480, 300],
  tiles3d: [320, 200],
  models: [480, 300],
  pointcloud: [480, 300],
  'moon-tycho': [240, 150],
  'mars-olympus-mons': [240, 150],
  'mars-valles-marineris': [320, 200],
  'vector-relief': [320, 200],
};

/**
 * Examples run only when named (`bun run test:visual tiles3d`, after `--record tiles3d`): the Lille photomesh refines
 * down to 5 cm tiles under its pitched camera whatever the viewport, ~110 b3dm (~12 MB even gzipped), too heavy for the
 * fixtures in the repository. Its fixtures and baseline are not committed. Valles Marineris likewise (~4 MB more of Mars
 * tiles): the relief of Mars is tested over Olympus Mons. The viewshed too while it is a prototype (the relief and the
 * BD TOPO buildings of Montmartre; a radar's coverage over Grenoble, at an altitude and in space), and the examples of external data heavy to record: the panoramas (iTowns' sample
 * images; Panoramax's tiles of Paris, 0.5 to 0.7 MB each gzipped; web-ifc's 6 MB of script for the IFC models and the section box), the swipes (two orthophotos, two photomeshes of Strasbourg), the Globe IGN (orthophotos, vector tiles, a WFS, the geocoding), the 3D Tiles features (Cesium's samples), the 3D panels, and the analyses of the
 * IGN's relief (the rising water's terrain grid, 4 MB of floats; the profile's orthophotos and relief of the Alps; the measure's Bâtiments 3D), the orthophotos on Bâtiments 3D's roofs, the building found in it (the BD TOPO's WFS, Bâtiments 3D), the private stream (nothing of its own without an account), LiDAR HD over France (a WMTS over the country, the points
 * found by the WFS as the camera moves), the virtual point cloud (four tiles of LiDAR HD, some 64 million points), the
 * COGs over the Mont Blanc (Sentinel-2 and the Copernicus DEM, read from their buckets), the relief of several sources
 * there (the IGN's model and the Terrain Tiles under Sentinel-2), the Gaussian splats (a sample of 3D Tiles on GitHub; the
 * square of Paris, 770 tiles on isard-data), the EPT of Los Angeles (the USGS's LiDAR on S3), the Potree lion (iTowns' samples, 44 MB), the WFS followed (the tiles a view takes at the edge of its reach vary from a
 * machine to another), the performance report (the Lille photomesh, turning), the raster within an area (the coastal chart, the orthophotos and the communes of the WFS), the map in time (seven periods of orthophotos, its clock running), the models along paths (moving: its clock running), the video in the scene (playing), the drone's video (playing, 6 MB).
 */
const OPT_IN = new Set([
  'pointcloud-potree',
  'pointcloud-ept',
  'wfs-tiles',
  'tiles3d',
  'mars-valles-marineris',
  'viewshed',
  'viewshed-mesh',
  'line-of-sight',
  'coverage',
  'coverage-volume',
  'drone-video',
  'diagnostics',
  'swipe-mesh',
  'globe-ign',
  'panoramas',
  'panoramax',
  'panoramax-360',
  'batiments-3d',
  'batiments-3d-theme',
  'ortho-roofs',
  'find-building',
  'ogc-features',
  'ogc-tiles',
  'private-sources',
  'lidar-hd',
  'vpc',
  'cog',
  'raster-mask',
  'time-series',
  'model-paths',
  'video',
  'projected-image',
  'relief-sources',
  'splats',
  'splats-paris',
  'perf-report',
  'ifc',
  'ifc-scene',
  'section-box',
  'swipe',
  'tiles3d-features',
  'panels',
  'flood',
  'profile',
  'measure',
]);

/**
 * The viewer (apps/viewer/dist), tested as an example: a committed GeoJSON (tests/visual/data) added by its `?data=`
 * query, on no basemap (nothing to record)
 */
const VIEWER = 'viewer';
const VIEWER_URL = '/viewer/?basemap=none&data=../data/viewer.geojson';

// The examples built, but the local scratch pages (`zz-*`, ignored by Git, never recorded)
const built = readdirSync(join(root, 'examples'), { withFileTypes: true })
  .filter(
    (e) => e.isDirectory() && !e.name.startsWith('zz-') && existsSync(join(root, 'examples/dist', e.name, 'main.js')),
  )
  .map((e) => e.name);
if (existsSync(join(root, 'apps/viewer/dist/main.js'))) built.push(VIEWER);
const views = Object.entries(VIEWS)
  .filter(([, [example]]) => built.includes(example))
  .map(([name]) => name);
/** An example's other versions, compared with its baseline: `<name>.python`, `<name>.react-native`, `<name>.element`
 * (its web component version) */
const VARIANTS = ['python', 'react-native', 'element'] as const;
type Variant = (typeof VARIANTS)[number];
const pythonStates = join(dir, 'python');
const variantOf = (name: string): [example: string, variant: Variant | undefined] => {
  const variant = VARIANTS.find((v) => name.endsWith(`.${v}`));

  return variant ? [name.slice(0, -variant.length - 1), variant] : [name, undefined];
};
/** Examples whose Python and React Native versions are not compared: animated, they are drawn at a fixed time only
 * in TypeScript (`?still`), which those versions cannot be asked for (the web component's, the same script, can) */
const NO_VARIANTS = STILL;
const variants = built.flatMap((name) => [
  ...(!NO_VARIANTS.has(name) && existsSync(join(root, 'examples/python', `${name}.py`)) ? [`${name}.python`] : []),
  ...(!NO_VARIANTS.has(name) && existsSync(join(root, 'examples/dist/react-native', name, 'main.js'))
    ? [`${name}.react-native`]
    : []),
  ...(existsSync(join(root, 'examples/dist/element', name, 'main.js')) ? [`${name}.element`] : []),
]);
const examples = [...built, ...views, ...variants]
  .filter((name) => {
    const [example] = variantOf(name);

    if (only.length === 0) return !OPT_IN.has(example);

    return (
      only.includes(name) || only.includes(example) || (only.includes(VIEWS[name]?.[0] ?? '') && !OPT_IN.has(name))
    );
  })
  .sort()
  .filter((_, i) => !shard || !shards || i % shards === shard - 1);

// The Python versions' states, made by their scripts (uv: the package's environment); none without uv
const pythonNames = examples.filter((name) => variantOf(name)[1] === 'python').map((name) => variantOf(name)[0]);

if (pythonNames.length) {
  const made = Bun.spawnSync(
    [
      'uv',
      '--directory',
      'packages/python',
      'run',
      'python',
      'scripts/snapshot.py',
      // Their WFS answered from the fixtures, as the TypeScript versions' requests are
      '--fixtures',
      fixtures,
      '--out',
      pythonStates,
      ...pythonNames,
    ],
    { cwd: root, stdout: 'inherit', stderr: 'inherit' },
  );

  if (!made.success) console.warn('the Python versions left out: their states not made (uv?)');
}
if (examples.length === 0) {
  console.error('no built example: bun run build');
  process.exit(1);
}

interface Fixture {
  url: string;
  /** The range asked for (point clouds), part of the fixture's key */
  range?: string;
  status: number;
  type: string;
}
const manifest: Record<string, Fixture> = existsSync(manifestPath)
  ? JSON.parse(readFileSync(manifestPath, 'utf8'))
  : {};
const used = new Set<string>();
const key = (url: string) => createHash('sha256').update(url).digest('hex').slice(0, 20);

/** The page replaying a Python version's state, as the documentation's (examples/python/live/<slug>/index.html) */
const pythonPage =
  '<!doctype html><html><head><meta charset="utf-8"><style>html, body { margin: 0; height: 100%; }</style></head>' +
  '<body><div id="map"></div><script type="module" src="../replay.js"></script></body></html>';

// The examples folder, as scripts/serve.ts serves it (its own port)
const server = Bun.serve({
  hostname: '127.0.0.1',
  port: 0,
  async fetch(request) {
    const path = normalize(new URL(request.url).pathname).replace(/^(\.\.[/\\])+/, '');
    // The examples, the viewer's build and the data it is given
    // The Python versions: the replaying page for each, its state, the widget's script
    const python = /^\/python-live\/([a-z0-9-]+)\/(index\.html)?$/.exec(path);

    if (python) return new Response(pythonPage, { headers: { 'Content-Type': 'text/html' } });
    if (path === '/python-live/replay.js') return new Response(Bun.file(join(root, 'examples/python/live/replay.js')));
    if (path === '/python-live/widget.js') {
      return new Response(Bun.file(join(root, 'packages/python/src/isard_map/static/widget.js')));
    }
    const state = /^\/python-live\/([a-z0-9-]+)\/state\.json$/.exec(path);

    if (state) return new Response(Bun.file(join(pythonStates, `${state[1]}.json`)));

    const mounts: [string, string][] = [
      ['/examples/', 'examples/'],
      ['/viewer/', 'apps/viewer/dist/'],
      ['/data/', 'tests/visual/data/'],
    ];
    const mount = mounts.find(([prefix]) => path.startsWith(prefix));

    if (!mount) return new Response('Not found', { status: 404 });

    const local = mount[1] + path.slice(mount[0].length);
    const file = Bun.file(join(root, local.endsWith('/') ? `${local}index.html` : local));

    return (await file.exists()) ? new Response(file) : new Response('Not found', { status: 404 });
  },
});
const origin = `http://127.0.0.1:${server.port}`;

const browser = await puppeteer.launch({
  executablePath: await testChrome(),
  headless: true,
  args: [
    '--use-angle=swiftshader',
    '--enable-unsafe-swiftshader',
    '--ignore-gpu-blocklist',
    '--no-sandbox',
    '--hide-scrollbars',
    '--font-render-hinting=none',
    `--window-size=${WIDTH},${HEIGHT}`,
  ],
  defaultViewport: { width: WIDTH, height: HEIGHT, deviceScaleFactor: 1 },
});

// Every request of every target (pages and their workers)
const session: CDPSession = await browser.target().createCDPSession();
let pending = 0;
let lastActivity = Date.now();
const missing = new Set<string>();
/** Every URL the current example's page and workers asked for */
const asked = new Set<string>();
/** Bodies are stored gzipped (<hash>.gz): the WFS GeoJSON, vector tiles and elevation compress 2 to 10 times */
const bodyPath = (h: string) => join(fixtures, `${h}.gz`);
/** What the fixtures answered for the current example */
const served = { requests: 0, bytes: 0 };
session.on('Fetch.requestPaused', (event: Protocol.Fetch.RequestPausedEvent) => {
  const { requestId, request } = event;

  asked.add(request.url);
  // isard where a version loads it from jsDelivr (the Python and React Native pages): the local build
  const isard = /^https:\/\/cdn\.jsdelivr\.net\/npm\/isard@[^/]+\/dist\/(.+)$/.exec(request.url)?.[1];

  if (isard) {
    const file = join(root, 'packages/typescript/dist', isard.split('?')[0] ?? '');
    const type = file.endsWith('.wasm') ? 'application/wasm' : 'text/javascript';

    session
      .send('Fetch.fulfillRequest', {
        requestId,
        responseCode: existsSync(file) ? 200 : 404,
        responseHeaders: [
          { name: 'Access-Control-Allow-Origin', value: '*' },
          { name: 'Content-Type', value: type },
        ],
        body: existsSync(file) ? readFileSync(file).toString('base64') : '',
      })
      .catch(() => {});

    return;
  }
  if (request.url.startsWith(origin) || request.url.startsWith('data:') || request.url.startsWith('blob:')) {
    session.send('Fetch.continueRequest', { requestId }).catch(() => {});

    return;
  }
  pending++;
  lastActivity = Date.now();
  answer(requestId, request)
    .catch((e) => console.warn(`  ${request.url}: ${e}`))
    .finally(() => {
      pending--;
      lastActivity = Date.now();
    });
});
await session.send('Fetch.enable', { patterns: [{ urlPattern: '*', requestStage: 'Request' }] });

/** Attempts at a URL the server turns away for too many requests (HTTP 429, the Géoplateforme past 10 a second) */
const BUSY_ATTEMPTS = 6;

const answer = async (requestId: string, request: Protocol.Network.Request): Promise<void> => {
  const range = request.headers.Range ?? request.headers.range;
  const h = key(range ? `${request.url}#${range}` : request.url);

  used.add(h);

  const cors = [
    { name: 'Access-Control-Allow-Origin', value: '*' },
    { name: 'Access-Control-Allow-Headers', value: '*' },
  ];

  if (request.method === 'OPTIONS') {
    await session.send('Fetch.fulfillRequest', { requestId, responseCode: 204, responseHeaders: cors });

    return;
  }
  if (record && !manifest[h]) {
    try {
      const headers: Record<string, string> = {
        'User-Agent': 'isard-visual-tests',
        // A range uncompressed, as a browser asks for it (a CDN's brotli of a range does not decode)
        ...(range ? { Range: range, 'Accept-Encoding': 'identity' } : {}),
      };
      let response = await fetch(request.url, { headers });

      for (let attempt = 1; response.status === 429 && attempt < BUSY_ATTEMPTS; attempt += 1) {
        await sleep(1000 * attempt);
        response = await fetch(request.url, { headers });
      }

      const body = Buffer.from(await response.arrayBuffer());

      writeFileSync(bodyPath(h), Bun.gzipSync(body, { level: 9 }));
      manifest[h] = {
        url: request.url,
        ...(range ? { range } : {}),
        status: response.status,
        type: response.headers.get('content-type') ?? 'application/octet-stream',
      };
    } catch (e) {
      console.warn(`  ${request.url}: ${e}`);
    }
  }

  const fixture = manifest[h];

  if (!fixture || !existsSync(bodyPath(h))) {
    missing.add(request.url);
    await session.send('Fetch.fulfillRequest', { requestId, responseCode: 404, responseHeaders: cors, body: '' });

    return;
  }

  const body = Buffer.from(Bun.gunzipSync(readFileSync(bodyPath(h))));

  served.requests++;
  served.bytes += body.length;
  await session.send('Fetch.fulfillRequest', {
    requestId,
    responseCode: fixture.status,
    responseHeaders: [...cors, { name: 'Content-Type', value: fixture.type }],
    body: body.toString('base64'),
  });
};

/** Counts the frames asked for; for frozen examples, pins performance.now and the rAF timestamps */
const instrument = (frozen: boolean) => `(() => {
  const raf = window.requestAnimationFrame.bind(window);
  // What the page's Content Security Policy refused (an example on a closed network sets a strict one)
  window.__csp = [];
  document.addEventListener('securitypolicyviolation', (e) => {
    window.__csp.push(e.effectiveDirective + ' ' + e.blockedURI);
  });
  window.__frames = 0;
  ${frozen ? 'const t = performance.now(); performance.now = () => t;' : ''}
  window.requestAnimationFrame = (callback) => {
    window.__frames++;
    return raf((now) => callback(${frozen ? 't' : 'now'}));
  };
  // The jobs sent to workers (a message with an id) until their answer (or their abort): a tile decoded in a worker
  // asks for no request nor frame meanwhile, yet the page is not done. Jobs older than WORKER_JOB_MS are dropped, for
  // workers that do not answer each message
  const jobs = new Map();
  const Native = window.Worker;
  window.__jobs = () => {
    const now = Date.now();
    jobs.forEach((at, key) => {
      if (now - at > ${WORKER_JOB_MS}) jobs.delete(key);
    });

    return jobs.size;
  };
  window.Worker = class extends Native {
    constructor(...args) {
      super(...args);
      this.tag = Math.random();
      this.addEventListener('message', (e) => {
        if (e.data?.id !== undefined) jobs.delete(this.tag + ':' + e.data.id);
      });
    }
    postMessage(message, transfer) {
      const key = this.tag + ':' + message?.id;

      if (message?.id !== undefined) message.type === 'abort' ? jobs.delete(key) : jobs.set(key, Date.now());

      return super.postMessage(message, transfer);
    }
  };
  // Only the map canvas is compared: HTML panels, controls and markers use the system fonts. A constructable sheet: a
  // strict Content Security Policy (an example on a closed network) refuses a <style>
  document.addEventListener('DOMContentLoaded', () => {
    const sheet = new CSSStyleSheet();
    sheet.replaceSync('body * { visibility: hidden !important; } #map canvas, iframe { visibility: visible !important; }');
    document.adoptedStyleSheets = [...document.adoptedStyleSheets, sheet];
  });
})();`;

const sleep = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));

mkdirSync(fixtures, { recursive: true });
mkdirSync(baselines, { recursive: true });
rmSync(out, { recursive: true, force: true });
mkdirSync(out, { recursive: true });

let failed = 0;
for (const name of examples) {
  // A version of an example: drawn as the example, compared with its baseline
  const [base, variant] = variantOf(name);

  if (variant === 'python' && !existsSync(join(pythonStates, `${base}.json`))) {
    console.log(`${name}: left out (no state)`);
    continue;
  }

  const frozen = FROZEN.has(base);
  const page = await browser.newPage();
  const errors: string[] = [];

  page.on('pageerror', (e) => errors.push(String(e)));

  const [width, height] = VIEWPORTS[base] ?? [WIDTH, HEIGHT];

  await page.setViewport({ width, height, deviceScaleFactor: 1 });
  await page.evaluateOnNewDocument(instrument(frozen));
  missing.clear();
  asked.clear();
  served.requests = 0;
  served.bytes = 0;

  const start = Date.now();
  const [example, view] = VIEWS[name] ?? [name, ''];
  const query = STILL.has(example) ? '?still' : (QUERIES[example] ?? '');
  const urls: Record<Variant, string> = {
    python: `/python-live/${base}/`,
    'react-native': `/examples/react-native/${base}/`,
    element: `/examples/element/${base}/${STILL.has(base) ? '?still' : (QUERIES[base] ?? '')}`,
  };
  const own = example === VIEWER ? VIEWER_URL : `/examples/${example}/${query}${view ? `#${view}` : ''}`;
  const url = variant ? urls[variant] : own;

  await page.goto(`${origin}${url}`, { waitUntil: 'load' });

  // The map's document: the page's, or the React Native view's iframe
  const frame =
    variant === 'react-native'
      ? await (await page.waitForSelector('iframe', { timeout: TIMEOUT_MS }))?.contentFrame()
      : page.mainFrame();

  if (!frame) throw new Error(`${name}: no frame`);
  await frame.waitForSelector('#map canvas', { timeout: TIMEOUT_MS });

  // Done: no request for QUIET_MS, no worker job unanswered and, unless frozen, no frame asked for during the last
  // second. A poll held up by the page's main thread (a long task: thousands of buildings extruded), or a tile still in
  // a worker, is no quiet time: what the page does next (the
  // basemap's label tiles) has not been asked for yet, so the count starts again after it
  let frames: unknown = -1;
  let still = 0;

  while (Date.now() - start < TIMEOUT_MS) {
    await sleep(250);

    const asked = Date.now();
    const now: unknown = await frame.evaluate('window.__frames');
    const jobs: unknown = await frame.evaluate('window.__jobs()');
    const busy = Date.now() - asked > BUSY_MS || (typeof jobs === 'number' && jobs > 0);

    if (busy) lastActivity = Date.now();
    still = now === frames && !busy ? still + 250 : 0;
    frames = now;
    if (pending === 0 && Date.now() - lastActivity >= QUIET_MS && (frozen || still >= 1000)) break;
  }
  if (frozen) await sleep(1000);
  // Two more frames, the last one composited
  await frame.evaluate('new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r)))');

  const refusedByCsp: unknown = await frame.evaluate('window.__csp');
  const violations = Array.isArray(refusedByCsp) ? refusedByCsp.map(String) : [];
  const canvas = await frame.$('#map canvas');
  const shot = Buffer.from((await canvas?.screenshot({ type: 'png' })) ?? []);

  await page.close();

  const timedOut = Date.now() - start >= TIMEOUT_MS;
  // An example on a closed network: a request to any other origin than its page's and the ones it allows went out
  const allowed = CLOSED[base];
  const leaked = allowed
    ? [...asked].filter((u) => {
        const at = new URL(u);

        return at.origin !== origin && !['data:', 'blob:'].includes(at.protocol) && !allowed.includes(at.origin);
      })
    : [];
  const notes = [
    `${served.requests} requests, ${(served.bytes / 1e6).toFixed(1)} MB`,
    timedOut ? 'not idle in time' : '',
    missing.size ? `${missing.size} requests without fixture (${[...missing][0]?.slice(0, 120)})` : '',
    errors.length ? `page errors: ${errors[0]}` : '',
    leaked.length ? `${leaked.length} requests off its network (${leaked[0]?.slice(0, 120)})` : '',
    violations.length ? `${violations.length} refused by its Content Security Policy (${violations[0]})` : '',
  ].filter(Boolean);
  const baseline = join(baselines, `${base}.png`);

  // The versions match their example's baseline, never write it
  if (update && variant) {
    console.log(`${name}: drawn ${notes.join('; ')}`);
    continue;
  }
  if (update) {
    writeFileSync(baseline, shot);
    console.log(`${name}: baseline written ${notes.join('; ')}`);
    continue;
  }
  if (!existsSync(baseline)) {
    console.log(`${name}: FAIL no baseline (--update)`);
    failed++;
    continue;
  }

  const a = PNG.sync.read(readFileSync(baseline));
  const b = PNG.sync.read(shot);
  const compare = (): number => {
    if (a.width !== b.width || a.height !== b.height) return 1;

    const diff = new PNG({ width: a.width, height: a.height });
    const count = pixelmatch(a.data, b.data, diff.data, a.width, a.height, { threshold: THRESHOLD });
    const ratio = count / (a.width * a.height);

    if (ratio > 0) writeFileSync(join(out, `${name}.diff.png`), PNG.sync.write(diff));

    return ratio;
  };
  const ratio = compare();
  const ok = ratio <= MAX_DIFF && leaked.length === 0 && violations.length === 0;

  // Shown on the run's summary in CI: fixtures to record if it keeps coming back
  if (missing.size && process.env.GITHUB_ACTIONS) {
    console.log(`::warning title=${name}: requests without fixture::${[...missing].join(' ')}`);
  }
  if (!ok) {
    failed++;
    writeFileSync(join(out, `${name}.png`), shot);
  }
  console.log(`${name}: ${ok ? 'ok' : 'FAIL'} ${(ratio * 100).toFixed(3)} % differ ${notes.join('; ')}`);
}

// Recording rewrites the set: fixtures of no request any more are removed
if (record) {
  Object.keys(manifest).forEach((h) => {
    if (only.length === 0 && !used.has(h)) {
      delete manifest[h];
      rmSync(bodyPath(h), { force: true });
    }
  });

  const sorted = Object.fromEntries(Object.entries(manifest).sort(([, x], [, y]) => x.url.localeCompare(y.url)));

  writeFileSync(manifestPath, `${JSON.stringify(sorted, null, 2)}\n`);
}

await browser.close();
server.stop(true);
if (failed) {
  console.error(`${failed} example(s) differ: see tests/visual/out`);
  process.exit(1);
}
