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
 *
 * Chrome: CHROME_PATH, else the macOS default.
 */
import { existsSync } from 'node:fs';
import { join, normalize } from 'node:path';
import puppeteer, { type Page } from 'puppeteer-core';

const root = join(import.meta.dir, '..');
const args = process.argv.slice(2);
const headed = args.includes('--headed');
const named = args.filter((a) => !a.startsWith('--'));
const examples = named.length ? named : ['vector-3d', 'vector-night', 'react/vector-3d', 'wind', 'wind-streets'];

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

// The examples folder, as scripts/serve.ts serves it
const server = Bun.serve({
  hostname: '127.0.0.1',
  port: 0,
  async fetch(request) {
    const path = normalize(new URL(request.url).pathname).replace(/^(\.\.[/\\])+/, '');

    if (!path.startsWith('/examples/')) return new Response('Not found', { status: 404 });

    const local = path.slice(1);
    const file = Bun.file(join(root, local.endsWith('/') ? `${local}index.html` : local));

    return (await file.exists()) ? new Response(file) : new Response('Not found', { status: 404 });
  },
});
const browser = await puppeteer.launch({
  executablePath: process.env.CHROME_PATH ?? '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome',
  headless: !headed,
  args: ['--ignore-gpu-blocklist', '--no-sandbox', `--window-size=${WIDTH},${HEIGHT}`],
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

const percentile = (sorted: number[], p: number) => sorted[Math.min(sorted.length - 1, Math.floor(sorted.length * p))];

for (const example of examples) {
  const page = await browser.newPage();

  await page.evaluateOnNewDocument(PROBE);
  await page.goto(`http://127.0.0.1:${server.port}/examples/${example}/`, { waitUntil: 'load' });
  await new Promise((r) => setTimeout(r, LOAD_MS));
  // The main thread's busy time (tasks, scripts), from Chrome's own counters
  const cdp = await page.createCDPSession();
  const busy = async () => {
    const { metrics } = await cdp.send('Performance.getMetrics');

    return (metrics.find((m) => m.name === 'TaskDuration')?.value ?? 0) * 1000;
  };

  await cdp.send('Performance.enable');

  const busyBefore = await busy();

  await page.evaluate('window.__perf.start = performance.now()');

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

await browser.close();
server.stop(true);
