/**
 * Visual regression tests of the examples and the viewer: each built example (`bun run build` first) drawn in
 * headless Chrome (SwiftShader, 640×400), every request answered from recorded fixtures, its map's canvas compared with
 * tests/visual/baseline/<name>.png. Docs: docs/contribute/visual-tests.md.
 *
 *   bun run test:visual                 every example, some at once (--jobs)
 *   bun run test:visual basic globe     only these (an example brings its views and versions)
 *   bun run test:visual --record        fetch the real URLs once and store them as fixtures (rewrites the set)
 *   bun run test:visual --update        rewrite the baselines
 *   bun run test:visual --shard=2/5     the second fifth of them (the CI draws them on five runners at once)
 *   bun run test:visual --jobs=4        four browsers at once (default: 3 here, 1 in CI and when recording)
 *
 * The parts: `visual/cases.ts` (what is drawn and how each case is opened), `visual/fixtures.ts` (the recorded network),
 * `visual/draw.ts` (a case drawn until its map is done), `visual/report.ts` (compared, and what is printed).
 *
 * Each example's Python, React Native and web component versions are drawn too (`<name>.python`, `<name>.react-native`,
 * `<name>.element`) and compared with the TypeScript version's baseline: the five versions draw the same map, one that
 * drifts fails. The Python version is its script's state (`snapshot.py --out`, its WFS answered from the fixtures; uv
 * needed, else they are left out) replayed by the notebook widget's script.
 *
 * Chrome: chrome-headless-shell at `TEST_CHROME`, downloaded once (`chrome.ts`), or CHROME_PATH.
 */
import { existsSync, mkdirSync, rmSync } from 'node:fs';
import { join } from 'node:path';
import puppeteer, { type Browser } from 'puppeteer-core';
import { testChrome } from './chrome.ts';
import { readArgs } from './shared/args.ts';
import { serveFiles } from './shared/server.ts';
import { type Case, casesToRun, HEIGHT, WIDTH } from './visual/cases.ts';
import { draw } from './visual/draw.ts';
import { fixtures, intercept } from './visual/fixtures.ts';
import { judge, line, type Result, summary } from './visual/report.ts';

const root = join(import.meta.dir, '..');
const dir = join(root, 'tests/visual');
const baselines = join(dir, 'baseline');
const out = join(dir, 'out');
const pythonStates = join(dir, 'python');

const args = readArgs();
const record = args.has('record');
const update = args.has('update') || record;
const only = args.named;
/** `--shard=i/n`: the i-th of n parts of the cases */
const [shard, shards] = (/^(\d+)\/(\d+)$/.exec(args.option('shard') ?? '') ?? []).slice(1).map(Number);
/**
 * Browsers drawing at once. SwiftShader draws on the CPU, each browser on several threads: three keep a laptop's cores
 * busy without a page timing out; the CI's runners have two cores, one browser each (five runners at once). A
 * recording runs one by default: the servers recorded from turn away too many requests at once (the Géoplateforme
 * past 10 a second)
 */
const jobs = Math.max(1, Number(args.option('jobs') ?? (process.env.CI || record ? 1 : 3)) || 1);

const cases = casesToRun(root, only, shard && shards ? [shard, shards] : undefined);

if (cases.length === 0) {
  console.error('no built example: bun run build');
  process.exit(1);
}

// The Python versions' states, made by their scripts (uv: the package's environment); none without uv
const pythonNames = cases.filter((c) => c.variant === 'python').map((c) => c.base);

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
      join(dir, 'fixtures'),
      '--out',
      pythonStates,
      ...pythonNames,
    ],
    { cwd: root, stdout: 'inherit', stderr: 'inherit' },
  );

  if (!made.success) console.warn('the Python versions left out: their states not made (uv?)');
}

/** The page replaying a Python version's state, as the documentation's (examples/python/live/<slug>/index.html) */
const pythonPage =
  '<!doctype html><html><head><meta charset="utf-8"><style>html, body { margin: 0; height: 100%; }</style></head>' +
  '<body><div id="map"></div><script type="module" src="../replay.js"></script></body></html>';

/** The Python versions' pages, made here: the replaying page, its script, the widget's, each one's state */
const pythonRoute = (path: string): Response | undefined => {
  const state = /^\/python-live\/([a-z0-9-]+)\/state\.json$/.exec(path);

  if (/^\/python-live\/([a-z0-9-]+)\/(index\.html)?$/.test(path)) {
    return new Response(pythonPage, { headers: { 'Content-Type': 'text/html' } });
  }
  if (path === '/python-live/replay.js') return new Response(Bun.file(join(root, 'examples/python/live/replay.js')));
  if (path === '/python-live/widget.js') {
    return new Response(Bun.file(join(root, 'packages/python/src/isard_map/static/widget.js')));
  }

  return state ? new Response(Bun.file(join(pythonStates, `${state[1]}.json`))) : undefined;
};

// The examples, the viewer's build and the data it is given, and the Python versions' pages
const { origin, stop } = serveFiles(root, {
  mounts: [
    ['/examples/', 'examples/'],
    ['/viewer/', 'apps/viewer/dist/'],
    ['/data/', 'tests/visual/data/'],
  ],
  route: pythonRoute,
});
const store = fixtures(join(dir, 'fixtures'), record);

// Found (or downloaded) once, before the browsers start: several at once would download it side by side
const executablePath = await testChrome();
const launch = (): Promise<Browser> =>
  puppeteer.launch({
    executablePath,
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

mkdirSync(baselines, { recursive: true });
rmSync(out, { recursive: true, force: true });
mkdirSync(out, { recursive: true });

const start = Date.now();
const results: Result[] = [];
let next = 0;

/** A case run to its outcome, its line printed */
const run = async (browser: Browser, traffic: Awaited<ReturnType<typeof intercept>>, test: Case): Promise<Result> => {
  if (test.variant === 'python' && !existsSync(join(pythonStates, `${test.base}.json`))) {
    return { name: test.name, status: 'skipped', reasons: [], warnings: ['no state (uv?)'], missing: [] };
  }

  const drawn = await draw(browser, traffic, origin, test);

  return judge(test, drawn, traffic, { baselines, out, update });
};

/** A browser taking the next case until none is left */
const worker = async () => {
  const browser = await launch();
  const traffic = await intercept(browser, origin, join(root, 'packages/typescript/dist'), store);

  for (let i = next++; i < cases.length; i = next++) {
    const test = cases[i];

    if (!test) break;

    const result = await run(browser, traffic, test).catch(
      (e): Result => ({ name: test.name, status: 'fail', reasons: [String(e)], warnings: [], missing: [] }),
    );

    results.push(result);
    console.log(line(result, results.length, cases.length));
    // Shown on the run's summary in CI: fixtures to record if it keeps coming back
    if (result.missing.length && process.env.GITHUB_ACTIONS) {
      console.log(`::warning title=${result.name}: requests without fixture::${result.missing.join(' ')}`);
    }
  }
  await browser.close();
};

await Promise.all(Array.from({ length: Math.min(jobs, cases.length) }, worker));

// Recording rewrites the set: without a name, the fixtures no request asked for are removed
if (record) store.save(only.length === 0);
stop();
results.sort((a, b) => a.name.localeCompare(b.name));
console.log(summary(results, { out, root, seconds: (Date.now() - start) / 1000, jobs }));
if (results.some((r) => r.status === 'fail')) process.exit(1);
