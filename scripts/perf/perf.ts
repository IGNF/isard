/**
 * Measures the frames of the heavy examples (`bun run build` first): each opened in Chrome on the real network, left
 * `LOAD_MS` to load, dragged around for `DRAG_MS`, then left alone `IDLE_MS`. Not a test (the numbers depend on the
 * machine and the network): a check to run before and after a change of the drawing or of the workers, on the same
 * machine.
 *
 *   bun run perf                        the 3D vector examples, by day and by night, and the winds' particles
 *   bun run perf vector-3d globe        only these
 *   bun run perf --headed               in a window (the machine's GPU as a page has it)
 *   bun run perf moves                  the benchmark's camera moves (issue #138), isard then MapLibre: each phase's
 *                                       frames and GPU calls (`bun run build:bench` first)
 *   bun run perf --angle=vulkan         headless on the GPU through ANGLE's Vulkan (Linux)
 *   bun run perf --report               a report (`map.report()`) recorded during the drag: what it costs, the drag's
 *                                       last third (GPU timed) apart
 *   bun run perf --uncapped             frames unbounded (no vsync, no frame rate limit): what a frame costs, past the
 *                                       display's rate
 *   bun run perf --root=<dir>           another checkout's build measured (as `perf:main` measures main)
 *   bun run perf phone                  a phone's memory over Paris, checked against iOS's limit (`perf-phone.ts`)
 *   bun run perf features               a million fills, lines and circles pushed by the page, as GeoJSON then as a
 *                                       GeoArrow table (`apps/bench/src/features.ts`, `bun run build:bench` first):
 *                                       the layer's creation, its first frame, its memory, then the drag
 *   bun run perf features --count=200000 fewer of them (`--kind=fills`, `--input=geojson`: only these)
 *   bun run perf features --crs=2154    the same given in Lambert-93, reprojected by the map
 *
 * Reading the output, per example (or features' page):
 *
 *   vector-3d    58 fps  p95  20.1 ms  max  48 ms  long tasks   2 (130 ms)  heap 85 MB  buffers 64 MB  draws/frame 40  main thread 6.2 ms/frame
 *                left alone 3 s: frames drawn 0
 *
 * - During the drag: the frames a second, the 95th percentile and the longest interval between frames, the main
 *   thread's tasks over 50 ms (their count and total), the JS heap alive after (collected first), the draw calls a
 *   frame (WebGL2's, or a WebGPU render pass's) and the main thread's busy time a frame (Chrome's own counter).
 * - Left alone: the frames the map drew while nothing moved. A still map draws 0; a playing flow draws each frame
 *   (the streets' wind is also zoomed out below street level, where its particles stop and the map should idle).
 * - Features' pages first print their layer's creation time, its first frame and its memory.
 * - `moves` prints a line per phase of the benchmark (fps, frame p50/p95/max, frames over 50 ms, long tasks, its draws
 *   and uploads), isard then MapLibre.
 *
 * Chrome: CHROME_PATH, else the installed one (`chrome.ts`). Behind a proxy, `https_proxy`.
 */
import { existsSync } from 'node:fs';
import { join } from 'node:path';
import puppeteer, { type Browser, type Page } from 'puppeteer-core';
import { refuseQuickBuild } from '../build/quick.ts';
import { readArgs } from '../shared/args.ts';
import { gpuFlags, proxyFlags, systemChrome, uncappedFlags } from '../shared/chrome.ts';
import { takeMeasureLock } from '../shared/measure-lock.ts';
import { serveFiles } from '../shared/server.ts';
import { gaps, percentile, sum } from '../shared/stats.ts';
import { PERF_EXAMPLES } from './examples.ts';

const args = readArgs();
// The checkout measured: this one, or another's build (`--root`: `perf:main` measures main with the checkout's script)
const root = args.option('root') ?? join(import.meta.dir, '../..');

// A phone's memory: its own scenario
if (args.named.includes('phone')) {
  await import('./perf-phone.ts');
  process.exit(0);
}

const WIDTH = 1280;
const HEIGHT = 800;
/** Left to load before the drag */
const LOAD_MS = 8000;
const DRAG_MS = 6000;
/** Left alone after the drag, its frames drawn counted */
const IDLE_MS = 3000;
/** Waited before: the drag's inertia ends (`map/gestures.ts`: about 1.5 s), its frames not idle */
const SETTLE_MS = 2000;
/** The width of the label column */
const LABEL = 20;

/** The benchmark's camera moves, run in place of the examples */
const moves = args.named.includes('moves');
/** The features pushed by the page, in place of the examples */
const features = args.named.includes('features');
const reporting = args.has('report');

/** A page measured while dragged: an example, left to load; a features' page, until its layer is drawn */
interface Target {
  label: string;
  path: string;
  features: boolean;
}

/** Each kind of feature layer from each input, `--kind` and `--input` narrowing them */
const featureTargets = (): Target[] => {
  const count = Number(args.option('count') ?? 1_000_000);
  const crs = args.option('crs');
  const kinds = args.option('kind')?.split(',') ?? ['fills', 'lines', 'circles'];
  const inputs = args.option('input')?.split(',') ?? ['geojson', 'geoarrow'];

  return kinds.flatMap((kind) =>
    inputs.map((input) => ({
      label: `${kind} ${input}`,
      path: `/bench/features.html?kind=${kind}&input=${input}&count=${count}${crs ? `&crs=${crs}` : ''}`,
      features: true,
    })),
  );
};

const chosen = args.named.length ? args.named : PERF_EXAMPLES;
const examples = moves || features ? [] : chosen;
const targets: Target[] = [
  ...examples.map((example) => ({ label: example, path: `/examples/${example}/`, features: false })),
  ...(features ? featureTargets() : []),
];

/** What is missing to run, said before Chrome starts */
const notBuilt = [
  ...examples.filter((e) => !existsSync(join(root, 'examples/dist', e, 'main.js'))).map((e) => `${e} (bun run build)`),
  ...((features && !existsSync(join(root, 'apps/bench/dist/features.js'))) ||
  (moves && !existsSync(join(root, 'apps/bench/dist/maplibre.js')))
    ? ['the benchmark (bun run build:bench)']
    : []),
];

if (notBuilt.length) {
  console.error(`Not built: ${notBuilt.join(', ')}`);
  process.exit(1);
}

refuseQuickBuild();
await takeMeasureLock();

/**
 * Run in the page before its scripts: the times of its frames, its long tasks and its draw calls, WebGL2's or a WebGPU
 * render pass's (in all, and the frames that drew any), from `window.__perf.start`
 */
const PROBE = `
  window.__perf = { frames: [], long: [], draws: 0, drawn: 0, start: Infinity };
  let calls = 0;
  const gl = WebGL2RenderingContext.prototype;
  const count = (proto, names) => names.forEach((name) => {
    const draw = proto[name];
    proto[name] = function (...a) { calls++; return draw.apply(this, a); };
  });
  count(gl, ['drawArrays', 'drawElements', 'drawArraysInstanced', 'drawElementsInstanced']);
  if (typeof GPURenderPassEncoder !== 'undefined')
    count(GPURenderPassEncoder.prototype, ['draw', 'drawIndexed', 'drawIndirect', 'drawIndexedIndirect']);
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

/** What `PROBE` recorded, read back with `MEASURE` */
interface Measure {
  frames: number[];
  long: number[];
  draws: number;
  drawn: number;
}

const isMeasure = (value: unknown): value is Measure =>
  typeof value === 'object' && value !== null && 'frames' in value && 'long' in value && 'drawn' in value;

const MEASURE =
  '({ frames: window.__perf.frames, long: window.__perf.long, draws: window.__perf.draws, drawn: window.__perf.drawn })';

const sleep = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));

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
  gpu?: { draws: number; textureUploads: number; bufferUploads: number; uploadMb: number };
}

const isBenchResult = (value: unknown): value is { engine: string; heapMb?: number; phases: PhaseLike[] } =>
  typeof value === 'object' && value !== null && 'engine' in value && 'phases' in value && Array.isArray(value.phases);

/** What a page's features took (`apps/bench/src/features.ts`) */
const isFeaturesResult = (
  value: unknown,
): value is { addMs: number; firstFrameMs: number; dataMb: number; layerMb: number } =>
  typeof value === 'object' && value !== null && 'addMs' in value && 'layerMb' in value;

/** The frames the map drew while left alone for `IDLE_MS`, once what moved it settled (`SETTLE_MS`) */
const idleFrames = async (page: Page): Promise<number> => {
  await sleep(SETTLE_MS);
  await page.evaluate('window.__perf.drawn = 0; window.__perf.start = performance.now()');
  await sleep(IDLE_MS);

  const measure: unknown = await page.evaluate(MEASURE);

  if (!isMeasure(measure)) throw new Error('the page gave no measure of its frames left alone');

  return measure.drawn;
};

/**
 * What the page still holds after a collection (bytes), once the drag's frames are read (its pause not among them):
 * its JS objects (V8's heap), and apart the memory of its ArrayBuffers (the engine's wasm memory, typed arrays). Without
 * the collection the heap is wherever the collector last ran: the same build's runs differed by 80 MB. Apart, because
 * the buffers alive at the collection jump between a few values from one run of the same build to the next (86, 91
 * or 119 MB in all on pointcloud-potree, 2026-12-15) while the objects stay within 0.2 MB
 */
const liveHeap = async (page: Page): Promise<{ objects: number; buffers: number }> => {
  const cdp = await page.createCDPSession();

  await cdp.send('HeapProfiler.collectGarbage');

  const usage: { usedSize: number; backingStorageSize?: number } = await cdp.send('Runtime.getHeapUsage');

  await cdp.detach();

  return { objects: usage.usedSize, buffers: usage.backingStorageSize ?? 0 };
};

/** The main thread's busy time so far (ms), from Chrome's own counters */
const mainThread = async (page: Page) => {
  const cdp = await page.createCDPSession();

  await cdp.send('Performance.enable');

  return async () => {
    const { metrics } = await cdp.send('Performance.getMetrics');

    return (metrics.find((m) => m.name === 'TaskDuration')?.value ?? 0) * 1000;
  };
};

/** A slow drag across the map and back, a figure of eight: the tiles follow, the trees and labels too */
const drag = async (page: Page) => {
  const [cx, cy] = [WIDTH / 2, HEIGHT / 2];
  const steps = Math.round(DRAG_MS / 16);

  await page.mouse.move(cx, cy);
  await page.mouse.down();
  for (let i = 0; i <= steps; i++) {
    const t = (i / steps) * 2 * Math.PI;

    await page.mouse.move(cx + 300 * Math.sin(t), cy + 150 * Math.sin(2 * t));
    await sleep(16);
  }
  await page.mouse.up();
};

/** A features' page waited on until its layer is drawn, what it took printed */
const awaitFeatures = async (page: Page, label: string) => {
  await page.waitForFunction('window.featuresResult', { timeout: 180_000, polling: 500 });

  const result: unknown = await page.evaluate('window.featuresResult');

  if (isFeaturesResult(result)) {
    console.log(
      label.padEnd(LABEL),
      `added in ${String(result.addMs).padStart(5)} ms, first frame ${String(result.firstFrameMs).padStart(5)} ms,`,
      `data ${result.dataMb} MB, layer ${result.layerMb} MB (JS heap)`,
    );
  }
};

/** With `--report`: the drag's last third (its frames GPU timed) and the report's own numbers */
const reportLine = async (page: Page, frames: number[], seconds: number) => {
  const since = (frames[0] ?? 0) + (seconds * 2000) / 3;
  const lastGaps = gaps(frames.filter((t) => t >= since));
  const reported: unknown = await page.evaluate('window.__report.then(() => window.__reported)');

  console.log(
    ''.padEnd(LABEL),
    `last third ${(lastGaps.length / Math.max(seconds / 3, 1e-3)).toFixed(0)} fps p95 ${(percentile(lastGaps, 0.95) ?? 0).toFixed(1)} ms;`,
    `report ${JSON.stringify(reported)}`,
  );
};

/** The frames drawn left alone; the streets' wind also zoomed out below street level, where its particles stop */
const idleLine = async (page: Page, label: string) => {
  const idle = await idleFrames(page);
  const zoomedOut = async () => {
    await page.mouse.move(WIDTH / 2, HEIGHT / 2);
    for (let i = 0; i < 12; i++) {
      await page.mouse.wheel({ deltaY: 400 });
      await sleep(50);
    }
    return `, zoomed out ${await idleFrames(page)}`;
  };
  const below = label.endsWith('wind-streets') ? await zoomedOut() : '';

  console.log(''.padEnd(LABEL), `left alone ${IDLE_MS / 1000} s: frames drawn ${idle}${below}`);
};

/** A page loaded, dragged and left alone, its lines printed */
const measureTarget = async (browser: Browser, origin: string, { label, path, features: pushed }: Target) => {
  const page = await browser.newPage();

  // A page that threw may show no map at 60 fps: its numbers are printed, and the run fails
  page.on('pageerror', (error) => {
    console.error(`${label}: page error: ${error}`);
    process.exitCode = 1;
  });
  await page.evaluateOnNewDocument(PROBE);
  // A report: the profiling hook keeps the page's maps (`window.__isardMaps`)
  if (reporting) await page.evaluateOnNewDocument(() => Reflect.set(globalThis, '__isardProfile', true));
  await page.goto(`${origin}${path}`, { waitUntil: 'load' });
  if (pushed) await awaitFeatures(page, label);
  else await sleep(LOAD_MS);

  const busy = await mainThread(page);
  const busyBefore = await busy();

  await page.evaluate('window.__perf.start = performance.now()');
  // The report recorded over the drag (not awaited: the drag starts now), its end and its reading timed
  if (reporting) {
    await page.evaluate(`window.__report = window.__isardMaps[0].report({ seconds: ${DRAG_MS / 1000} }).then((r) => {
      window.__reported = { ms: Math.round(performance.now() - window.__perf.start), gpuMs: r.gpu?.ms, limit: r.limit.by };
    }); undefined`);
  }
  await drag(page);

  const busyMs = (await busy()) - busyBefore;
  const measure: unknown = await page.evaluate(MEASURE);

  if (!isMeasure(measure) || measure.frames.length < 2) throw new Error(`${label}: no frame measured during the drag`);

  const { frames, long, draws } = measure;
  const heap = await liveHeap(page);
  const intervals = gaps(frames);
  const seconds = ((frames.at(-1) ?? 0) - (frames[0] ?? 0)) / 1000;
  const perFrame = Math.max(frames.length, 1);

  console.log(
    label.padEnd(LABEL),
    `${(intervals.length / Math.max(seconds, 1e-3)).toFixed(0).padStart(4)} fps`,
    `p95 ${(percentile(intervals, 0.95) ?? 0).toFixed(1).padStart(5)} ms`,
    `max ${(intervals.at(-1) ?? 0).toFixed(0).padStart(4)} ms`,
    `long tasks ${String(long.length).padStart(3)} (${sum(long).toFixed(0)} ms)`,
    `heap ${(heap.objects / 1e6).toFixed(0)} MB`,
    `buffers ${(heap.buffers / 1e6).toFixed(0)} MB`,
    `draws/frame ${(draws / perFrame).toFixed(0)}`,
    `main thread ${(busyMs / perFrame).toFixed(1)} ms/frame`,
  );
  if (reporting) await reportLine(page, frames, seconds);
  await idleLine(page, label);
  await page.close();
};

/** A phase of the benchmark's moves in one line */
const phaseLine = (p: PhaseLike): string =>
  [
    p.phase.padEnd(20),
    `${String(p.fps).padStart(5)} fps`,
    `p50 ${String(p.frameP50).padStart(5)}`,
    `p95 ${String(p.frameP95).padStart(5)}`,
    `max ${String(p.frameMax ?? '').padStart(4)} ms`,
    `>50 ms ${String(p.over50 ?? '').padStart(3)}`,
    `long ${String(p.longTaskMs ?? '').padStart(4)} ms`,
    p.gpu
      ? `draws ${p.gpu.draws} uploads ${p.gpu.textureUploads} textures ${p.gpu.bufferUploads} buffers (${p.gpu.uploadMb} MB)`
      : `basemap ${p.groundAfterMs ?? 'never'} ms`,
  ].join('  ');

/** The benchmark's camera moves played by an engine's page, a line per phase */
const measureMoves = async (browser: Browser, origin: string, engine: string) => {
  const page = await browser.newPage();

  await page.goto(`${origin}/bench/${engine}.html?scenario=moves`, { waitUntil: 'load' });
  await page.waitForFunction('window.benchResult', { timeout: 180_000, polling: 1000 });

  const result: unknown = await page.evaluate('window.benchResult');

  if (!isBenchResult(result)) throw new Error(`${engine}: the benchmark's page gave no result`);
  console.log(`${result.engine}${result.heapMb === undefined ? '' : `, heap ${result.heapMb} MB`}`);
  result.phases.forEach((p) => {
    console.log(`  ${phaseLine(p)}`);
  });
  await page.close();
};

// The examples and the benchmark's pages (apps/bench, as /bench/)
const { origin, stop } = serveFiles(root, {
  mounts: [
    ['/examples/', 'examples/'],
    ['/bench/', 'apps/bench/'],
  ],
});
const browser = await puppeteer.launch({
  executablePath: systemChrome(),
  headless: !args.has('headed'),
  args: [
    '--ignore-gpu-blocklist',
    '--no-sandbox',
    `--window-size=${WIDTH},${HEIGHT}`,
    // The features' page weighs its layer after a collection
    ...(features ? ['--js-flags=--expose-gc'] : []),
    ...gpuFlags(args.option('angle')),
    ...uncappedFlags(args.has('uncapped')),
    ...proxyFlags(),
  ],
  defaultViewport: { width: WIDTH, height: HEIGHT, deviceScaleFactor: 1 },
});

for (const target of targets) await measureTarget(browser, origin, target);
if (moves) {
  for (const engine of ['isard', 'maplibre']) await measureMoves(browser, origin, engine);
}

await browser.close();
stop();
