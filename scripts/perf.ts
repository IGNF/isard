/**
 * Measures the frames of the heavy examples (`bun run build` first): each is opened in Chrome on the real network, left
 * to load, then dragged around for a few seconds; the frames drawn, the slowest ones, the main thread's long tasks and
 * the JS heap are printed for the drag, with the WebGL draw calls and the main thread's time a frame; then the map is
 * left alone a few seconds and the frames it drew counted (0 for a still map; the streets' wind is also zoomed out below
 * street level, where its particles stop and the map should idle). Not a test (the numbers depend on the machine and the network): a check to run
 * before and after a change of the drawing or of the workers.
 *
 *   bun run perf                        the 3D vector examples, by day and by night, and the winds' particles
 *   bun run perf vector-3d globe        only these
 *   bun run perf --headed               in a window (the machine's GPU as a page has it)
 *   bun run perf moves                  the benchmark's camera moves (issue #138), isard then MapLibre: each phase's
 *                                       frames and WebGL calls (`bun run build:bench` first)
 *   bun run perf --angle=vulkan         headless on the GPU through ANGLE's Vulkan (Linux: its GL backends give no
 *                                       WebGL2 headless)
 *   bun run perf --report               a report (`map.report()`) recorded during the drag: what it costs, the drag's
 *                                       last third (GPU timed) apart
 *   bun run perf --renderer=webgl2      on the engine's WebGL2 fallback (WebGPU hidden from the page, as `bun run port`)
 *   bun run perf phone                  a phone's memory over Paris, checked against iOS's limit (`perf-phone.ts`)
 *   bun run perf features               a million fills, lines and circles pushed by the page, as GeoJSON then as a
 *                                       GeoArrow table (`apps/bench/src/features.ts`, `bun run build:bench` first):
 *                                       the layer's creation, its first frame, its memory, then the drag
 *   bun run perf features --count=200000 fewer of them (`--kind=fills`, `--input=geojson`: only these)
 *   bun run perf features --crs=2154    the same given in Lambert-93, reprojected by the map
 *
 * Chrome: CHROME_PATH, else the installed one (`chrome.ts`).
 */
import { existsSync } from 'node:fs';
import { join, normalize } from 'node:path';
import puppeteer, { type Page } from 'puppeteer-core';
import { systemChrome } from './chrome.ts';

const root = join(import.meta.dir, '..');
const args = process.argv.slice(2);

// A phone's memory: its own scenario
if (args.includes('phone')) {
  await import('./perf-phone.ts');
  process.exit(0);
}

const headed = args.includes('--headed');
const named = args.filter((a) => !a.startsWith('--'));
/** The benchmark's camera moves, run in place of the examples */
const moves = named.includes('moves');
/** The features pushed by the page, in place of the examples */
const features = named.includes('features');
const option = (name: string) => args.find((a) => a.startsWith(`--${name}=`))?.slice(name.length + 3);
const count = Number(option('count') ?? 1_000_000);
const DEFAULT_EXAMPLES = ['vector-3d', 'vector-night', 'react/vector-3d', 'wind', 'wind-streets'];
const chosen = named.length ? named : DEFAULT_EXAMPLES;
const examples = moves || features ? [] : chosen;
/** Each kind of feature layer, from each input */
const featurePages = features
  ? (option('kind')?.split(',') ?? ['fills', 'lines', 'circles']).flatMap((kind) =>
      (option('input')?.split(',') ?? ['geojson', 'geoarrow']).map((input) => ({
        label: `${kind} ${input}`,
        path: `/bench/features.html?kind=${kind}&input=${input}&count=${count}${option('crs') ? `&crs=${option('crs')}` : ''}`,
      })),
    )
  : [];
const angle = option('angle');
const fallback = args.includes('--renderer=webgl2');
const reporting = args.includes('--report');
// Chrome takes the proxy without the trailing slash `https_proxy` often has
const proxy = (process.env.https_proxy ?? process.env.HTTPS_PROXY)?.replace(/\/$/, '');

const WIDTH = 1280;
const HEIGHT = 800;
/** Left to load before the drag */
const LOAD_MS = 8000;
const DRAG_MS = 6000;
/** Left alone after the drag, its frames drawn counted */
const IDLE_MS = 3000;

const missing = examples.filter((e) => !existsSync(join(root, 'examples/dist', e, 'main.js')));

if (missing.length) {
  console.error(`Not built: ${missing.join(', ')} (bun run build)`);
  process.exit(1);
}
if (features && !existsSync(join(root, 'apps/bench/dist/features.js'))) {
  console.error('The benchmark is not built (bun run build:bench)');
  process.exit(1);
}
if (moves && !existsSync(join(root, 'apps/bench/dist/maplibre.js'))) {
  console.error('The benchmark is not built (bun run build:bench)');
  process.exit(1);
}

// The examples folder, as scripts/serve.ts serves it
const server = Bun.serve({
  hostname: '127.0.0.1',
  port: 0,
  async fetch(request) {
    const path = normalize(new URL(request.url).pathname).replace(/^(\.\.[/\\])+/, '');

    // The examples, and the benchmark's pages (apps/bench, as /bench/)
    const bench = path.startsWith('/bench/') ? `apps/bench/${path.slice('/bench/'.length)}` : undefined;
    const local = path.startsWith('/examples/') ? path.slice(1) : bench;

    if (local === undefined) return new Response('Not found', { status: 404 });

    const file = Bun.file(join(root, local.endsWith('/') ? `${local}index.html` : local));

    return (await file.exists()) ? new Response(file) : new Response('Not found', { status: 404 });
  },
});
const browser = await puppeteer.launch({
  executablePath: systemChrome(),
  headless: !headed,
  args: [
    '--ignore-gpu-blocklist',
    '--no-sandbox',
    `--window-size=${WIDTH},${HEIGHT}`,
    // The features' page weighs its layer after a collection
    ...(features ? ['--js-flags=--expose-gc'] : []),
    ...(angle ? [`--use-angle=${angle}`, ...(angle === 'vulkan' ? ['--enable-features=Vulkan'] : [])] : []),
    // Behind a proxy (`https_proxy`), the tiles through it, the page served here directly
    ...(proxy ? [`--proxy-server=${proxy}`, '--proxy-bypass-list=127.0.0.1'] : []),
  ],
  defaultViewport: { width: WIDTH, height: HEIGHT, deviceScaleFactor: 1 },
});

/** What the page records: the times of its frames, its long tasks and its WebGL draw calls (in all, and the frames
 * that drew any), from `start` */
const PROBE = `
  window.__perf = { frames: [], long: [], draws: 0, drawn: 0, start: Infinity };
  let calls = 0;
  const gl = WebGL2RenderingContext.prototype;
  ['drawArrays', 'drawElements', 'drawArraysInstanced', 'drawElementsInstanced'].forEach((name) => {
    const draw = gl[name];
    gl[name] = function (...a) { calls++; return draw.apply(this, a); };
  });
  const frame = (t) => {
    if (t >= window.__perf.start) {
      window.__perf.frames.push(t);
      window.__perf.draws += calls;
      if (calls > 0) window.__perf.drawn++;
    }
    calls = 0;
    requestAnimationFrame(frame);
  };
  requestAnimationFrame(frame);
  new PerformanceObserver((list) => list.getEntries().forEach((e) => {
    if (e.startTime >= window.__perf.start) window.__perf.long.push(e.duration);
  })).observe({ type: 'longtask', buffered: true });
`;

interface Measure {
  frames: number[];
  long: number[];
  draws: number;
  drawn: number;
  heap: number;
}

const isMeasure = (value: unknown): value is Measure =>
  typeof value === 'object' && value !== null && 'frames' in value && 'long' in value && 'heap' in value;

const MEASURE =
  '({ frames: window.__perf.frames, long: window.__perf.long, draws: window.__perf.draws, drawn: window.__perf.drawn, heap: performance.memory?.usedJSHeapSize ?? 0 })';

/** The frames the map drew while left alone for `IDLE_MS` */
const idleFrames = async (page: Page): Promise<number> => {
  await page.evaluate('window.__perf.drawn = 0; window.__perf.start = performance.now()');
  await new Promise((r) => setTimeout(r, IDLE_MS));

  const measure: unknown = await page.evaluate(MEASURE);

  return isMeasure(measure) ? measure.drawn : -1;
};

/** A phase of the benchmark's result, as apps/bench/src/scenario.ts makes it */
interface PhaseLike {
  phase: string;
  fps: number;
  frameP50: number;
  frameP95: number;
  frameMax?: number;
  over50?: number;
  longTaskMs?: number;
  groundAfterMs?: number;
  gl?: { draws: number; bindTexture: number; texUploads: number; uploadMb: number; getParameter: number };
}

const isBenchResult = (value: unknown): value is { engine: string; heapMb?: number; phases: PhaseLike[] } =>
  typeof value === 'object' && value !== null && 'engine' in value && 'phases' in value && Array.isArray(value.phases);

const percentile = (sorted: number[], p: number) => sorted[Math.min(sorted.length - 1, Math.floor(sorted.length * p))];

/** What a page's features took (`apps/bench/src/features.ts`) */
const isFeaturesResult = (
  value: unknown,
): value is { addMs: number; firstFrameMs: number; dataMb: number; layerMb: number } =>
  typeof value === 'object' && value !== null && 'addMs' in value && 'layerMb' in value;

/** The pages measured: the examples, left to load; the features' page, until its layer is drawn */
const pages = [
  ...examples.map((example) => ({ label: example, path: `/examples/${example}/`, features: false })),
  ...featurePages.map((page) => ({ ...page, features: true })),
];

for (const { label: example, path, features: pushed } of pages) {
  const page = await browser.newPage();

  await page.evaluateOnNewDocument(PROBE);
  // The WebGL2 fallback: WebGPU hidden from the page
  if (fallback) {
    await page.evaluateOnNewDocument(() => {
      Object.defineProperty(Navigator.prototype, 'gpu', { get: () => undefined });
    });
  }
  // A report: the profiling hook keeps the page's maps (`window.__isardMaps`)
  if (reporting) await page.evaluateOnNewDocument(() => Reflect.set(globalThis, '__isardProfile', true));
  await page.goto(`http://127.0.0.1:${server.port}${path}`, { waitUntil: 'load' });
  if (pushed) {
    await page.waitForFunction('window.featuresResult', { timeout: 180_000, polling: 500 });

    const result: unknown = await page.evaluate('window.featuresResult');

    if (isFeaturesResult(result)) {
      console.log(
        example.padEnd(20),
        `added in ${String(result.addMs).padStart(5)} ms, first frame ${String(result.firstFrameMs).padStart(5)} ms,`,
        `data ${result.dataMb} MB, layer ${result.layerMb} MB (JS heap)`,
      );
    }
  } else await new Promise((r) => setTimeout(r, LOAD_MS));
  // The main thread's busy time (tasks, scripts), from Chrome's own counters
  const cdp = await page.createCDPSession();
  const busy = async () => {
    const { metrics } = await cdp.send('Performance.getMetrics');

    return (metrics.find((m) => m.name === 'TaskDuration')?.value ?? 0) * 1000;
  };

  await cdp.send('Performance.enable');

  const busyBefore = await busy();

  await page.evaluate('window.__perf.start = performance.now()');
  // The report recorded over the drag (not awaited: the drag starts now), its end and its reading timed
  if (reporting) {
    await page.evaluate(`window.__report = window.__isardMaps[0].report({ seconds: ${DRAG_MS / 1000} }).then((r) => {
      window.__reported = { ms: Math.round(performance.now() - window.__perf.start), renderer: r.renderer, gpuMs: r.gpu?.ms, limit: r.limit.by };
    }); undefined`);
  }

  // A slow drag across the map and back: the tiles follow, the trees and labels too
  const [cx, cy] = [WIDTH / 2, HEIGHT / 2];
  const steps = Math.round(DRAG_MS / 16);

  await page.mouse.move(cx, cy);
  await page.mouse.down();
  for (let i = 0; i <= steps; i++) {
    const t = (i / steps) * 2 * Math.PI;

    await page.mouse.move(cx + 300 * Math.sin(t), cy + 150 * Math.sin(2 * t));
    await new Promise((r) => setTimeout(r, 16));
  }
  await page.mouse.up();

  const busyMs = (await busy()) - busyBefore;
  const measure: unknown = await page.evaluate(MEASURE);
  const { frames, long, draws, heap } = isMeasure(measure) ? measure : { frames: [], long: [], draws: 0, heap: 0 };
  const gaps = frames
    .slice(1)
    .map((t, i) => t - (frames[i] ?? t))
    .sort((a, b) => a - b);
  const seconds = ((frames.at(-1) ?? 0) - (frames[0] ?? 0)) / 1000;

  console.log(
    example.padEnd(20),
    `${(gaps.length / Math.max(seconds, 1e-3)).toFixed(0).padStart(4)} fps`,
    `p95 ${(percentile(gaps, 0.95) ?? 0).toFixed(1).padStart(5)} ms`,
    `max ${(gaps.at(-1) ?? 0).toFixed(0).padStart(4)} ms`,
    `long tasks ${String(long.length).padStart(3)} (${long.reduce((a, b) => a + b, 0).toFixed(0)} ms)`,
    `heap ${(heap / 1e6).toFixed(0)} MB`,
    `draws/frame ${(draws / Math.max(frames.length, 1)).toFixed(0)}`,
    `main thread ${(busyMs / Math.max(frames.length, 1)).toFixed(1)} ms/frame`,
  );
  if (reporting) {
    // The drag's last third, its frames GPU timed, apart
    const since = (frames[0] ?? 0) + (seconds * 2000) / 3;
    const last = frames.filter((t) => t >= since);
    const lastGaps = last
      .slice(1)
      .map((t, i) => t - (last[i] ?? t))
      .sort((a, b) => a - b);
    const reported: unknown = await page.evaluate('window.__report.then(() => window.__reported)');

    console.log(
      ''.padEnd(20),
      `last third ${(lastGaps.length / Math.max(seconds / 3, 1e-3)).toFixed(0)} fps p95 ${(percentile(lastGaps, 0.95) ?? 0).toFixed(1)} ms;`,
      `report ${JSON.stringify(reported)}`,
    );
  }

  // Left alone: a still map draws nothing; a playing flow draws each frame, unless its particles are out of sight
  const idle = await idleFrames(page);
  let out = '';

  if (example.endsWith('wind-streets')) {
    // Below street level: the streets' wind has no square, its particles stop
    await page.mouse.move(cx, cy);
    for (let i = 0; i < 12; i++) {
      await page.mouse.wheel({ deltaY: 400 });
      await new Promise((r) => setTimeout(r, 50));
    }
    await new Promise((r) => setTimeout(r, 2000));
    out = `, zoomed out ${await idleFrames(page)}`;
  }
  console.log(''.padEnd(20), `left alone ${IDLE_MS / 1000} s: frames drawn ${idle}${out}`);
  await page.close();
}

/** A phase's numbers in one line */
const phaseLine = (p: PhaseLike): string =>
  [
    p.phase.padEnd(20),
    `${String(p.fps).padStart(5)} fps`,
    `p50 ${String(p.frameP50).padStart(5)}`,
    `p95 ${String(p.frameP95).padStart(5)}`,
    `max ${String(p.frameMax ?? '').padStart(4)} ms`,
    `>50 ms ${String(p.over50 ?? '').padStart(3)}`,
    `long ${String(p.longTaskMs ?? '').padStart(4)} ms`,
    p.gl
      ? `draws ${p.gl.draws} bindTexture ${p.gl.bindTexture} tex up ${p.gl.texUploads} (${p.gl.uploadMb} MB) getParameter ${p.gl.getParameter}`
      : `basemap ${p.groundAfterMs ?? 'never'} ms`,
  ].join('  ');

if (moves) {
  for (const engine of ['isard', 'maplibre']) {
    const page = await browser.newPage();

    await page.goto(`http://127.0.0.1:${server.port}/bench/${engine}.html?scenario=moves`, { waitUntil: 'load' });
    await page.waitForFunction('window.benchResult', { timeout: 180_000, polling: 1000 });

    const result: unknown = await page.evaluate('window.benchResult');

    if (isBenchResult(result)) {
      console.log(`${result.engine}${result.heapMb === undefined ? '' : `, heap ${result.heapMb} MB`}`);
      result.phases.forEach((p) => {
        console.log(`  ${phaseLine(p)}`);
      });
    }
    await page.close();
  }
}

await browser.close();
server.stop(true);
