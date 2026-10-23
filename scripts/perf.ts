/**
 * Measures the frames of the heavy examples (`bun run build` first): each is opened in Chrome on the real network, left
 * to load, then dragged around for a few seconds; the frames drawn, the slowest ones, the main thread's long tasks and
 * the JS heap are printed for the drag. Not a test (the numbers depend on the machine and the network): a check to run
 * before and after a change of the drawing or of the workers.
 *
 *   bun run perf                        the 3D vector examples, by day and by night, and the wind's particles
 *   bun run perf vector-3d globe        only these
 *   bun run perf --headed               in a window (the machine's GPU as a page has it)
 *
 * Chrome: CHROME_PATH, else the macOS default.
 */
import { existsSync } from 'node:fs';
import { join, normalize } from 'node:path';
import puppeteer from 'puppeteer-core';

const root = join(import.meta.dir, '..');
const args = process.argv.slice(2);
const headed = args.includes('--headed');
const named = args.filter((a) => !a.startsWith('--'));
const examples = named.length ? named : ['vector-3d', 'vector-night', 'react/vector-3d', 'wind'];

const WIDTH = 1280;
const HEIGHT = 800;
/** Left to load before the drag */
const LOAD_MS = 8000;
const DRAG_MS = 6000;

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

/** What the page records: the times of its frames and its long tasks, from `start` */
const PROBE = `
  window.__perf = { frames: [], long: [], start: Infinity };
  const frame = (t) => { if (t >= window.__perf.start) window.__perf.frames.push(t); requestAnimationFrame(frame); };
  requestAnimationFrame(frame);
  new PerformanceObserver((list) => list.getEntries().forEach((e) => {
    if (e.startTime >= window.__perf.start) window.__perf.long.push(e.duration);
  })).observe({ type: 'longtask', buffered: true });
`;

interface Measure {
  frames: number[];
  long: number[];
  heap: number;
}

const isMeasure = (value: unknown): value is Measure =>
  typeof value === 'object' && value !== null && 'frames' in value && 'long' in value && 'heap' in value;

const percentile = (sorted: number[], p: number) => sorted[Math.min(sorted.length - 1, Math.floor(sorted.length * p))];

for (const example of examples) {
  const page = await browser.newPage();

  await page.evaluateOnNewDocument(PROBE);
  await page.goto(`http://127.0.0.1:${server.port}/examples/${example}/`, { waitUntil: 'load' });
  await new Promise((r) => setTimeout(r, LOAD_MS));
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

  const measure: unknown = await page.evaluate(
    '({ frames: window.__perf.frames, long: window.__perf.long, heap: performance.memory?.usedJSHeapSize ?? 0 })',
  );
  const { frames, long, heap } = isMeasure(measure) ? measure : { frames: [], long: [], heap: 0 };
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
  );
  await page.close();
}

await browser.close();
server.stop(true);
