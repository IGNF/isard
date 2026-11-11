/**
 * A phone's memory over a city (#248): an iPhone emulated (390 × 844 CSS pixels, three device pixels a CSS pixel,
 * touch, its pointer coarse: the map's `'auto'` budgets a touch screen's), Paris tilted 65° by `example`, then moved
 * across the city in long moves, the memory read after each:
 *
 * - the JavaScript heaps of the page and of its workers (their used sizes);
 * - their WebAssembly memories (the engine's, the workers' modules'), which grow to their peak and never shrink;
 * - what the map holds on the GPU (`map.memory()`), within its budget;
 * - the renderer process's physical footprint, as macOS's `footprint` reads it: the browser's own besides (its
 *   allocators, the GPU's transfer buffers, the canvases), told but not checked (desktop Chrome's, not Safari's).
 *
 * iOS closes a page past about a gigabyte, its workers and what it holds on the GPU included: what isard holds (the
 * heaps, the WebAssembly memories and the GPU's) is checked against `BUDGET_MB`, leaving Safari its own, the process
 * failing past it. Not a phone: a check of what the page keeps, before and after a change of the tiles' memory; the
 * phone's own measure is Xcode's Memory instrument (Paris tilted 65° held 640 to 715 MB at `'medium'`).
 *
 *   bun run perf phone                  Paris by night (`vector-night`), the 3D vector map
 *   bun run perf phone batiments-3d     another example
 */
import { execSync } from 'node:child_process';
import { existsSync } from 'node:fs';
import { join, normalize } from 'node:path';
import puppeteer, { type CDPSession, KnownDevices } from 'puppeteer-core';

const root = join(import.meta.dir, '..');
/** What isard may hold at most (MB): iOS's gigabyte, less some 256 MB for Safari's own */
const BUDGET_MB = 768;
/** The moves across Paris: center (longitude, latitude), zoom, bearing; each flown to at 65° */
const MOVES: [number, number, number, number][] = [
  [2.3499, 48.853, 16.5, -20],
  [2.2945, 48.8584, 16, 40],
  [2.3364, 48.8606, 16.5, 120],
  [2.3522, 48.8566, 15.5, 200],
  [2.3876, 48.8483, 16, 280],
  [2.3324, 48.8867, 16.5, 10],
  [2.3008, 48.8738, 16, 90],
  [2.3632, 48.8714, 16.5, 170],
  [2.3488, 48.8462, 16, 250],
  [2.3215, 48.8423, 16.5, 330],
  [2.377, 48.8651, 15.5, 60],
  [2.3499, 48.853, 16.5, -20],
];
/** A move's flight, then left to load */
const FLIGHT_MS = 2500;
const SETTLE_MS = 5000;

const example = process.argv.slice(2).find((a) => !a.startsWith('--') && a !== 'phone') ?? 'vector-night';

if (!existsSync(join(root, 'examples/dist', example, 'main.js'))) {
  console.error(`Not built: ${example} (bun run build)`);
  process.exit(1);
}

const server = Bun.serve({
  hostname: '127.0.0.1',
  port: 0,
  async fetch(request) {
    const path = normalize(new URL(request.url).pathname).replace(/^(\.\.[/\\])+/, '');
    const file = Bun.file(join(root, path.endsWith('/') ? `${path}index.html` : path));

    return (await file.exists()) ? new Response(file) : new Response('Not found', { status: 404 });
  },
});
const proxy = (process.env.https_proxy ?? process.env.HTTPS_PROXY)?.replace(/\/$/, '');
const browser = await puppeteer.launch({
  executablePath: process.env.CHROME_PATH ?? '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome',
  args: [
    '--no-sandbox',
    '--enable-unsafe-webgpu',
    '--ignore-gpu-blocklist',
    // One renderer process: the page's
    '--renderer-process-limit=1',
    ...(proxy ? [`--proxy-server=${proxy}`, '--proxy-bypass-list=127.0.0.1'] : []),
  ],
});
const page = await browser.newPage();
const DEVICE = 'iPhone 15 Pro';
const device = KnownDevices[DEVICE];
const session = await page.createCDPSession();
// The processes are known to the browser's own session
const browserSession = await browser.target().createCDPSession();
const mb = (bytes: number) => bytes / 2 ** 20;

/** Keeps the memories of the WebAssembly instances a context makes (`__wasmMemories`), run in the page and in each
 * worker as it starts (its modules instantiated after) */
const WASM_PROBE = `(() => {
  const memories = (globalThis.__wasmMemories = []);
  const keep = (result) => {
    const memory = (result.instance ?? result)?.exports?.memory;
    if (memory instanceof WebAssembly.Memory) memories.push(memory);
    return result;
  };
  for (const name of ['instantiate', 'instantiateStreaming']) {
    const original = WebAssembly[name];
    WebAssembly[name] = (...args) => original.apply(WebAssembly, args).then(keep);
  }
})()`;
const WASM_BYTES = '(globalThis.__wasmMemories ?? []).reduce((sum, m) => sum + m.buffer.byteLength, 0)';

/** The JavaScript heap a session's runtime uses (bytes; 0 for one gone) */
const heapOf = async (s: CDPSession): Promise<number> =>
  (await s.send('Runtime.getHeapUsage').catch(() => undefined))?.usedSize ?? 0;

/** A process's physical footprint (bytes), as macOS's `footprint` reads it */
const footprintOf = (pid: number): number => {
  const out = execSync(`footprint --pid ${pid} 2>/dev/null || true`).toString();
  const found = /Footprint:\s*([\d.]+)\s*(KB|MB|GB)/.exec(out);
  const scale = { KB: 2 ** 10, MB: 2 ** 20, GB: 2 ** 30 }[found?.[2] ?? 'KB'] ?? 1;

  return found ? Number(found[1]) * scale : 0;
};

/** The renderer processes' physical footprint (bytes) */
const rendererBytes = async (): Promise<number> => {
  const { processInfo } = await browserSession.send('SystemInfo.getProcessInfo');

  return processInfo.filter((p) => p.type === 'renderer').reduce((sum, p) => sum + footprintOf(p.id), 0);
};

/** What the map holds on the GPU (bytes) and its budget, as `map.memory()` says */
const gpuBytes = async (): Promise<[number, number]> => {
  const held: unknown = await page.evaluate(
    '(() => { const m = window.__isardMaps?.[0]?.memory(); return m ? [m.held, m.budget] : [0, 0]; })()',
  );

  return Array.isArray(held) ? [Number(held[0]) || 0, Number(held[1]) || 0] : [0, 0];
};

await page.emulate(device);
await page.evaluateOnNewDocument(WASM_PROBE);
await page.evaluateOnNewDocument(() => Reflect.set(globalThis, '__isardProfile', true));
page.on('workercreated', (worker) => {
  worker.evaluate(WASM_PROBE).catch(() => undefined);
});
await page.goto(`http://127.0.0.1:${server.port}/examples/${example}/`, { waitUntil: 'load' });
await new Promise((r) => setTimeout(r, SETTLE_MS));

const coarse: unknown = await page.evaluate("matchMedia('(pointer: coarse)').matches");
const column = (bytes: number, width = 6) => `${mb(bytes).toFixed(0).padStart(width)} MB`;

console.log(`${example} on an emulated ${DEVICE}${coarse ? '' : ' (NOT taken for a touch screen)'}`);
console.log("  move  page heap  workers  WebAssembly  GPU / budget        isard  process (browser's own besides)");

let most = 0;

for (const [k, [lon, lat, zoom, bearing]] of MOVES.entries()) {
  await page.evaluate(
    `window.__isardMaps[0].flyTo({ center: [${lon}, ${lat}], zoom: ${zoom}, pitch: 65, bearing: ${bearing} }, { duration: ${FLIGHT_MS} })`,
  );
  await new Promise((r) => setTimeout(r, FLIGHT_MS + SETTLE_MS));

  const workers = page.workers();
  const [pageHeap, workerHeaps, wasm, [gpu, budget], footprint] = await Promise.all([
    heapOf(session),
    Promise.all(workers.map((w) => heapOf(w.client))).then((h) => h.reduce((a, b) => a + b, 0)),
    Promise.all([page.evaluate(WASM_BYTES), ...workers.map((w) => w.evaluate(WASM_BYTES).catch(() => 0))]).then((w) =>
      w.reduce((a: number, b: unknown) => a + (Number(b) || 0), 0),
    ),
    gpuBytes(),
    rendererBytes(),
  ]);
  const isard = pageHeap + workerHeaps + wasm + gpu;

  most = Math.max(most, isard);
  console.log(
    `  ${String(k + 1).padStart(4)}  ${column(pageHeap)}  ${column(workerHeaps, 4)}  ${column(wasm, 8)}  ${column(gpu, 4)} / ${mb(budget).toFixed(0)} MB  ${column(isard)}  ${column(footprint)}`,
  );
}

await browser.close();
server.stop(true);

const within = mb(most) <= BUDGET_MB;

console.log(
  `  isard held ${mb(most).toFixed(0)} MB at most, budget ${BUDGET_MB} MB: ${within ? 'within it' : 'PAST IT'}`,
);
if (!within) process.exit(1);
