/**
 * Profiles the frames of a page while its camera moves: per phase, the page's frames per second and their intervals, the
 * map's frames drawn a second (fewer under `targetFrameRate`), the WebGL draw calls and state changes a frame, the
 * engine's CPU time a frame (its 'render' event) and its GPU time a frame and a second, in all and by part (the backdrop, the ground, each layer, the shadows: `GeoMap.gpuTimings`). What tells whether a scene
 * is bound by the CPU and the API (many draws and state changes, milliseconds of CPU) or by the GPU (its time a frame).
 *
 * The GPU's parts need WebGPU's `timestamp-query` (not the WebGL2 fallback); without it, the GPU column stays empty.
 * The page's map is found by the profiling hook (`window.__isardProfile` set before isard loads: every map made is kept
 * in `window.__isardMaps`), so any page using isard works, an application's
 * included. The moves are relative to its camera when loaded: a pan of a third of the screen, a zoom out of three levels
 * and back, a turn of 60°, a tilt of 15°, back to the start.
 *
 *   bun run profile vector-3d network      examples of the repository (`bun run build` first)
 *   bun run profile --url=http://…         any page (an application served elsewhere)
 *   bun run profile --angle=vulkan         headless on the GPU through ANGLE's Vulkan (Linux)
 *   bun run profile --headed               in a window (the machine's GPU as a page has it)
 *   bun run profile --size=1864x943        the viewport (default 1280x800)
 *   bun run profile --parts                the GPU's parts phase by phase too
 *   bun run profile --renderer=webgl2      through the WebGL2 fallback (WebGPU hidden from the page): its draw calls
 *   bun run profile --before='map.setSun(undefined)'   run on the page's map before the moves (what a part costs)
 *
 * Chrome: CHROME_PATH, else the macOS default. Behind a proxy, `https_proxy`.
 */
import { join, normalize } from 'node:path';
import puppeteer from 'puppeteer-core';

const root = join(import.meta.dir, '..');
const args = process.argv.slice(2);
const option = (name: string) => args.find((a) => a.startsWith(`--${name}=`))?.slice(name.length + 3);
const named = args.filter((a) => !a.startsWith('--'));
const url = option('url');
const examples = named.length ? named : ['vector-3d'];
const pages = url ? [url] : examples;
const [WIDTH, HEIGHT] = (option('size') ?? '1280x800').split('x').map(Number) as [number, number];
const angle = option('angle');
const proxy = (process.env.https_proxy ?? process.env.HTTPS_PROXY)?.replace(/\/$/, '');
/** Left to load before the moves */
const LOAD_MS = Number(option('wait') ?? 15_000);
/** Run on the page's map once loaded, before the moves */
const before = option('before');
/** The WebGL2 fallback: WebGPU hidden from the page */
const fallback = option('renderer') === 'webgl2';

// The examples folder, as scripts/serve.ts serves it
const server = Bun.serve({
  hostname: '127.0.0.1',
  port: 0,
  async fetch(request) {
    const path = normalize(new URL(request.url).pathname).replace(/^(\.\.[/\\])+/, '');
    const file = Bun.file(join(root, path.endsWith('/') ? `${path}index.html` : path));

    return (await file.exists()) ? new Response(file) : new Response('Not found', { status: 404 });
  },
});
const browser = await puppeteer.launch({
  executablePath: process.env.CHROME_PATH ?? '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome',
  headless: !args.includes('--headed'),
  args: [
    '--ignore-gpu-blocklist',
    // WebGPU's timestamps unquantized (100 µs steps otherwise)
    '--enable-webgpu-developer-features',
    '--no-sandbox',
    `--window-size=${WIDTH},${HEIGHT + 90}`,
    ...(angle ? [`--use-angle=${angle}`, ...(angle === 'vulkan' ? ['--enable-features=Vulkan'] : [])] : []),
    ...(proxy ? [`--proxy-server=${proxy}`, '--proxy-bypass-list=127.0.0.1'] : []),
  ],
  defaultViewport: { width: WIDTH, height: HEIGHT, deviceScaleFactor: 1 },
});

/** In the page before it loads: the profiling hook, and every WebGL call counted by name (the frame's counts in
 * `__profile.calls`, read and cleared by the frame loop below) */
const PROBE = `
  window.__isardProfile = true;
  window.__profile = { calls: {} };
  const gl = WebGL2RenderingContext.prototype;
  Object.getOwnPropertyNames(gl).forEach((name) => {
    const d = Object.getOwnPropertyDescriptor(gl, name);
    if (typeof d.value !== 'function' || name === 'constructor') return;
    const f = d.value;
    gl[name] = function (...a) { const c = window.__profile.calls; c[name] = (c[name] || 0) + 1; return f.apply(this, a); };
  });
`;

/** The moves and their measures, run in the page: per frame its time, its WebGL calls, the engine's CPU time ('render'),
 * the GPU time of the last frame measured and its parts */
const MOVES = `async () => {
  const map = window.__isardMaps[0];
  // A layer's kind by its methods, the first it has (a bundle minifies the classes' names): the vector tiles, the
  // extrusions and the models have a drape as the 3D Tiles do
  const KINDS = [
    ['setCosts', 'network'], ['setSublayers', 'vector tiles'], ['setAnchors', 'extrusions'], ['setInstances', 'models'],
    ['setDrape', 'tiles3d'], ['setUniform', 'ground'], ['setField', 'flow'], ['setGroups', 'symbols'],
    ['setValues', 'features'],
  ];
  const kind = (layer) =>
    'implementation' in layer
      ? 'custom'
      : (KINDS.find(([method]) => typeof layer[method] === 'function')?.[1] ?? layer.constructor.name);
  const gpu = map.setGpuTiming(true);
  const start = map.getCamera();
  const { width, height } = map.getContainer().getBoundingClientRect();
  const across = map.unproject?.([width * 0.66, height * 0.5]);
  const steps = [
    ['pan', { center: across ? [across[0], across[1]] : start.center }, 2000],
    ['zoom out', { zoom: start.zoom - 3 }, 2000],
    ['zoom in', { zoom: start.zoom }, 2000],
    ['turn', { bearing: start.bearing + 60 }, 2000],
    ['tilt', { pitch: Math.min(start.pitch + 15, 70) }, 1500],
    ['back', start, 2500],
  ];
  let cpu = [];
  const off = map.on('render', ({ ms }) => cpu.push(ms));
  const phases = [];
  let camera = start;
  for (const [name, change, ms] of steps) {
    camera = { ...camera, ...change };
    const frames = [];
    let run = true;
    let last = performance.now();
    window.__profile.calls = {};
    cpu = [];
    const loop = (t) => {
      const calls = window.__profile.calls;
      window.__profile.calls = {};
      const timings = gpu ? map.gpuTimings() : undefined;
      frames.push({ gap: t - last, calls, gpu: timings && timings.frame !== frames.at(-1)?.gpu?.frame ? timings : undefined });
      last = t;
      if (run) requestAnimationFrame(loop);
    };
    requestAnimationFrame(loop);
    map.easeTo(camera, ms);
    await new Promise((r) => setTimeout(r, ms + 150));
    run = false;
    phases.push({
      name,
      frames: frames.slice(1).map((f) => ({
        gap: f.gap,
        calls: f.calls,
        gpu: f.gpu && { ms: f.gpu.ms, parts: f.gpu.parts.map((p) => ({ name: p.layer ? kind(p.layer) + ' ' + p.layer.id : p.part, ms: p.ms })) },
      })),
      cpu: [...cpu],
    });
  }
  off();
  map.setGpuTiming(false);
  return { gpu, phases };
}`;

interface Frame {
  gap: number;
  calls: Record<string, number>;
  gpu?: { ms: number; parts: { name: string; ms: number }[] };
}

interface Profile {
  gpu: boolean;
  phases: { name: string; frames: Frame[]; cpu: number[] }[];
}

const isProfile = (value: unknown): value is Profile =>
  typeof value === 'object' && value !== null && 'phases' in value && Array.isArray(value.phases);

/** The median and the 95th percentile of some values, formatted */
const spread = (values: number[]): string => {
  const sorted = values.filter(Number.isFinite).sort((a, b) => a - b);
  const at = (p: number) => sorted[Math.min(sorted.length - 1, Math.floor(sorted.length * p))] ?? Number.NaN;

  return sorted.length ? `${at(0.5).toFixed(1)}/${at(0.95).toFixed(1)}` : '–';
};

/** WebGL calls a frame: the draws, the programs, the textures bound, the other state changes */
const callsOf = (frames: Frame[]) => {
  const total = (pick: (name: string) => boolean) =>
    frames.reduce((sum, f) => sum + Object.entries(f.calls).reduce((s, [n, c]) => s + (pick(n) ? c : 0), 0), 0) /
    Math.max(frames.length, 1);
  const draws = total((n) => n.startsWith('draw'));
  const programs = total((n) => n === 'useProgram');
  const textures = total((n) => n === 'bindTexture');
  const state = total((n) => !n.startsWith('draw') && !n.startsWith('get') && !n.startsWith('is'));

  return { draws, programs, textures, state: state - programs - textures };
};

for (const target of pages) {
  const page = await browser.newPage();

  await page.evaluateOnNewDocument(
    fallback ? `Object.defineProperty(Navigator.prototype, 'gpu', { get: () => undefined });${PROBE}` : PROBE,
  );
  await page.goto(target.startsWith('http') ? target : `http://127.0.0.1:${server.port}/examples/${target}/`, {
    waitUntil: 'load',
  });
  await page.waitForFunction('window.__isardMaps?.length > 0', { timeout: 60_000 });
  await new Promise((r) => setTimeout(r, LOAD_MS));
  if (before) {
    await page.evaluate(`(async (map) => { ${before} })(window.__isardMaps[0])`);
    await new Promise((r) => setTimeout(r, 3000));
  }

  const result: unknown = await page.evaluate(`(${MOVES})()`);

  if (!isProfile(result)) {
    console.log(`${target}: no profile`);
    await page.close();
    continue;
  }
  console.log(
    `${target}${result.gpu ? '' : ' (no GPU timing: no timestamp-query)'}\n` +
      '  phase       fps  drawn   frame p50/p95 ms   draws  programs  textures  state   CPU p50/p95 ms  GPU p50/p95 ms  GPU ms/s',
  );
  result.phases.forEach(({ name, frames, cpu }) => {
    const gaps = frames.map((f) => f.gap);
    const seconds = gaps.reduce((a, b) => a + b, 0) / 1000;
    const c = callsOf(frames);
    const gpuMs = frames.flatMap((f) => (f.gpu ? [f.gpu.ms] : []));

    console.log(
      [
        `  ${name.padEnd(10)}`,
        (gaps.length / Math.max(seconds, 1e-3)).toFixed(0).padStart(4),
        // The map's frames (its 'render' events), under the page's under a target frame rate or a still map
        (cpu.length / Math.max(seconds, 1e-3)).toFixed(0).padStart(6),
        spread(gaps).padStart(15),
        c.draws.toFixed(0).padStart(9),
        c.programs.toFixed(0).padStart(8),
        c.textures.toFixed(0).padStart(9),
        c.state.toFixed(0).padStart(6),
        spread(cpu).padStart(16),
        spread(gpuMs).padStart(15),
        // The GPU's work a second: what a lower frame rate saves
        (gpuMs.reduce((a, b) => a + b, 0) / Math.max(seconds, 1e-3)).toFixed(0).padStart(9),
      ].join(' '),
    );
  });

  // The GPU's parts, their mean over the frames measured: the costliest first; over every phase, and each with --parts
  const byPart = (label: string, frames: Frame[]) => {
    const parts = new Map<string, number[]>();

    frames.forEach((f) => {
      f.gpu?.parts.forEach((p) => {
        parts.set(p.name, [...(parts.get(p.name) ?? []), p.ms]);
      });
    });
    if (!parts.size) return;

    const mean = (v: number[]) => v.reduce((a, b) => a + b, 0) / v.length;

    console.log(
      `  ${label}: ${[...parts]
        .sort((a, b) => mean(b[1]) - mean(a[1]))
        .slice(0, 8)
        .map(([n, v]) => `${n} ${mean(v).toFixed(1)}`)
        .join(', ')}`,
    );
  };

  byPart(
    'GPU by part, mean ms',
    result.phases.flatMap((p) => p.frames),
  );
  if (args.includes('--parts')) {
    result.phases.forEach(({ name, frames }) => {
      byPart(`  ${name}`, frames);
    });
  }
  await page.close();
}

await browser.close();
server.stop(true);
