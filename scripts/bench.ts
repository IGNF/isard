/**
 * The benchmark's 3D scenes from the command line (issue #178, `bun run build:bench` first): each engine of a scene
 * opened in Chrome on the real network and played to its end, twice (the first round warms the servers, the second,
 * in reverse order, is the reference), each run in a browser context of its own: an empty cache, then a table of the reference round in Markdown. Besides what the
 * page measures (`apps/bench/src/scenario.ts`), the bytes downloaded in each phase, the workers' included, as Chrome
 * counts them on the wire.
 *
 *   bun run bench buildings             Bâtiments 3D: isard, isard through its WebGL2 fallback, then iTowns (also lidar,
 *                                       relief, tiles3d)
 *   bun run bench relief --headed       in a window (the machine's GPU as a page has it)
 *   bun run bench lidar --angle=vulkan  headless on the GPU through ANGLE's Vulkan (Linux)
 *
 * Chrome: CHROME_PATH, else the macOS default. Behind a proxy, `https_proxy`.
 */
import { existsSync } from 'node:fs';
import { join, normalize } from 'node:path';
import puppeteer, { type CDPSession, type Target } from 'puppeteer-core';
import { ISOLATED, proxy as viaProxy } from './bench-server.ts';

const root = join(import.meta.dir, '..');
const args = process.argv.slice(2);
const option = (name: string) => args.find((a) => a.startsWith(`--${name}=`))?.slice(name.length + 3);
const scene = args.find((a) => !a.startsWith('--')) ?? 'buildings';
const headed = args.includes('--headed');
const angle = option('angle');
const proxy = (process.env.https_proxy ?? process.env.HTTPS_PROXY)?.replace(/\/$/, '');
const ENGINES: Record<string, string[]> = {
  tiles3d: ['isard', 'isard-webgl2', 'itowns', 'tiles-renderer'],
  buildings: ['isard', 'isard-webgl2', 'itowns'],
  lidar: ['isard', 'isard-webgl2', 'itowns'],
  relief: ['isard', 'isard-webgl2', 'itowns'],
};
const engines = ENGINES[scene];

if (!engines) {
  console.error(`No scene ${scene}: ${Object.keys(ENGINES).join(', ')}`);
  process.exit(1);
}
if (!existsSync(join(root, 'apps/bench/dist/itowns.js'))) {
  console.error('The benchmark is not built (bun run build:bench)');
  process.exit(1);
}

const server = Bun.serve({
  hostname: '127.0.0.1',
  port: 0,
  idleTimeout: 60,
  async fetch(request) {
    const path = normalize(new URL(request.url).pathname).replace(/^(\.\.[/\\])+/, '');
    const proxied = await viaProxy(path);

    if (proxied) return proxied;
    if (!path.startsWith('/bench/')) return new Response('Not found', { status: 404 });

    const local = `apps/bench/${path.slice('/bench/'.length)}`;
    const file = Bun.file(join(root, local.endsWith('/') ? `${local}index.html` : local));

    return (await file.exists())
      ? new Response(file, { headers: ISOLATED })
      : new Response('Not found', { status: 404 });
  },
});
const browser = await puppeteer.launch({
  executablePath: process.env.CHROME_PATH ?? '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome',
  headless: !headed,
  args: [
    '--ignore-gpu-blocklist',
    '--enable-unsafe-webgpu',
    '--no-sandbox',
    '--window-size=1280,890',
    // A window behind another or in the background keeps its frames (Chrome slows them otherwise, and the fps with)
    '--disable-background-timer-throttling',
    '--disable-backgrounding-occluded-windows',
    '--disable-renderer-backgrounding',
    ...(angle ? [`--use-angle=${angle}`, ...(angle === 'vulkan' ? ['--enable-features=Vulkan'] : [])] : []),
    ...(proxy ? [`--proxy-server=${proxy}`, '--proxy-bypass-list=127.0.0.1'] : []),
  ],
  defaultViewport: { width: 1280, height: 800, deviceScaleFactor: 1 },
});

/** A phase of the page's result, the numbers shown here */
interface Phase {
  phase: string;
  fps: number;
  frameP95: number;
  slowFrames: number;
  longTaskMs?: number;
  groundAfterMs?: number;
  meshAfterMs?: number;
  idleAfterMs?: number;
  meshHalfMs?: number;
}

interface Result {
  engine: string;
  phases: Phase[];
  heapMb?: number;
  jsMb?: number;
  gpuMb?: number;
  firstImageMs?: number;
  info: string;
}

const isResult = (value: unknown): value is Result =>
  typeof value === 'object' && value !== null && 'engine' in value && 'phases' in value && Array.isArray(value.phases);

/** An engine played to the end of the scene: its result, and the MB downloaded in each phase */
const play = async (engine: string): Promise<{ result: Result; mb: Map<string, number> }> => {
  // A context of its own: an empty cache, what the engine shows downloaded (the servers warm in the second round)
  const context = await browser.createBrowserContext();
  const page = await context.newPage();
  // isard through its WebGL2 fallback: its own page, WebGPU hidden (a browser without it, as the others draw)
  const fallback = engine === 'isard-webgl2';

  if (fallback) {
    await page.evaluateOnNewDocument(() => {
      Object.defineProperty(Navigator.prototype, 'gpu', { get: () => undefined });
    });
  }
  /** The phase the page is in, polled, and the bytes of each request as it finishes, by phase */
  let phase = '0 page';
  const bytes = new Map<string, number>();
  const sessions: CDPSession[] = [];
  const count = (session: CDPSession) => {
    session.on('Network.loadingFinished', (event: { encodedDataLength: number }) => {
      bytes.set(phase, (bytes.get(phase) ?? 0) + event.encodedDataLength);
    });
    sessions.push(session);
  };
  // The workers' requests too, in their own targets (a module worker comes as a target of type 'other')
  const attach = async (target: Target) => {
    if (!/\.worker\.js$|worker/.test(target.url()) || target.type() === 'page') return;

    const session = await target.createCDPSession().catch(() => undefined);

    if (session) {
      count(session);
      await session.send('Network.enable').catch(() => {});
    }
  };
  const main = await page.createCDPSession();

  browser.on('targetcreated', attach);
  count(main);
  await main.send('Network.enable');
  await page.goto(`http://127.0.0.1:${server.port}/bench/${fallback ? 'isard' : engine}.html?scenario=${scene}`, {
    waitUntil: 'load',
  });

  const polling = setInterval(() => {
    page
      .evaluate('window.benchPhase')
      .then((p) => {
        if (typeof p === 'string') phase = p;
      })
      .catch(() => {});
  }, 200);

  await page.waitForFunction('window.benchResult', { timeout: 300_000, polling: 1000 });
  clearInterval(polling);

  const result: unknown = await page.evaluate('window.benchResult');

  browser.off('targetcreated', attach);
  await context.close();
  if (!isResult(result)) throw new Error(`${engine}: no result`);

  return {
    result: fallback ? { ...result, engine: `${result.engine} (WebGL2)` } : result,
    mb: new Map([...bytes].map(([name, b]) => [name, Math.round((b / 1048576) * 10) / 10])),
  };
};

const rounds: { result: Result; mb: Map<string, number> }[][] = [[], []];

for (const engine of engines) rounds[0]?.push(await play(engine));
for (const engine of [...engines].reverse()) rounds[1]?.unshift(await play(engine));

const reference = rounds[1] ?? [];
const s = (ms: number | undefined) => (ms === undefined ? 'never' : (ms / 1000).toFixed(1));
const total = (mb: Map<string, number>) => Math.round([...mb.values()].reduce((a, b) => a + b, 0));
const motion = (r: Result) => r.phases.filter((p) => /^[246] /.test(p.phase));
const fps = (r: Result) => {
  const phases = motion(r);

  return Math.round(phases.reduce((n, p) => n + p.fps, 0) / Math.max(phases.length, 1));
};
const row = (label: string, value: (r: { result: Result; mb: Map<string, number> }) => string | number) =>
  `| ${label} | ${reference.map((r) => value(r)).join(' | ')} |`;

console.log(`\n${scene}: the second round (warm servers)\n`);
console.log(`| | ${reference.map((r) => r.result.engine).join(' | ')} |`);
console.log(`|---|${reference.map(() => '---').join('|')}|`);
[
  row('Frames while moving (fps, mean of the moves)', ({ result }) => fps(result)),
  row('Frame p95 while moving (ms, worst move)', ({ result }) => Math.max(...motion(result).map((p) => p.frameP95))),
  row('Main thread blocked (ms, long tasks)', ({ result }) =>
    result.phases.reduce((n, p) => n + (p.longTaskMs ?? 0), 0),
  ),
  row('First image (s)', ({ result }) => s(result.firstImageMs)),
  row('France complete (s)', ({ result }) => s(result.phases.find((p) => p.phase.startsWith('1'))?.idleAfterMs)),
  row('Complete after the flight (s)', ({ result }) =>
    s(result.phases.find((p) => p.phase.startsWith('3'))?.idleAfterMs),
  ),
  ...(scene === 'relief'
    ? []
    : [row('Jump: half shown (s)', ({ result }) => s(result.phases.find((p) => p.phase.startsWith('7'))?.meshHalfMs))]),
  row('Jump: complete (s)', ({ result }) => s(result.phases.find((p) => p.phase.startsWith('7'))?.idleAfterMs)),
  row('Downloaded (MB, whole run)', ({ mb }) => total(mb)),
  row('JavaScript heap (MB, page)', ({ result }) => result.heapMb ?? 'n/a'),
  row('JavaScript + WebAssembly (MB, workers included)', ({ result }) => result.jsMb ?? 'n/a'),
  row('GPU memory allocated (MB)', ({ result }) => result.gpuMb ?? 'n/a'),
].forEach((line) => {
  console.log(line);
});
console.log('\nPer phase (second round): fps, p95 ms, MB downloaded');
reference.forEach(({ result, mb }) => {
  console.log(`  ${result.engine}: ${result.info}`);
  result.phases.forEach((p) => {
    console.log(
      `    ${p.phase.padEnd(28)} ${String(p.fps).padStart(5)} fps  p95 ${String(p.frameP95).padStart(6)}  ${String(mb.get(p.phase) ?? 0).padStart(6)} MB`,
    );
  });
});

await browser.close();
server.stop(true);
