/**
 * A thematic map of 3D Tiles kept steady (#249): never a tile drawn a frame without its features' colors. The example
 * (Bâtiments 3D by an attribute, else the one given) is opened with its 3D Tiles layers in magenta, a color no theme
 * has: each frame the browser draws is captured (`Page.startScreencast`) while the camera moves, while the theme
 * changes (the page's `<select>`, each of its options) and still, and its magenta pixels counted. A tile drawn in the
 * layer's color (its features not colored yet, as the tiles refine) shows magenta; the check fails on any frame with
 * more than `--tolerance` of them (default 30, the antialiased edges of a JPEG frame).
 *
 *   bun run build && bun run feature-colors                  WebGPU, then the WebGL2 fallback
 *   bun run feature-colors --renderer=webgl2 --headed       one renderer, in a window (the real GPU)
 *   bun run feature-colors tiles3d-features                 another example
 *   bun run feature-colors --angle=vulkan                   headless on the GPU through ANGLE's Vulkan (Linux)
 *   bun run feature-colors --frames=out                     the first frame of each step saved there, to look at
 *
 * The Bâtiments 3D's server answers a few origins only: its files are fetched here and given to the page. Chrome:
 * CHROME_PATH, else the macOS default. Behind a proxy, `https_proxy`.
 */
import { mkdirSync, writeFileSync } from 'node:fs';
import { join, normalize } from 'node:path';
import { PNG } from 'pngjs';
import puppeteer, { type CDPSession, type Page, type Protocol } from 'puppeteer-core';

const root = join(import.meta.dir, '..');
const args = process.argv.slice(2);
const option = (name: string) => args.find((a) => a.startsWith(`--${name}=`))?.slice(name.length + 3);
const example = args.find((a) => !a.startsWith('--')) ?? 'batiments-3d-theme';
const renderer = option('renderer');
const renderers = renderer ? [renderer] : ['webgpu', 'webgl2'];
const tolerance = Number(option('tolerance') ?? 30);
const headed = args.includes('--headed');
const saved = option('frames');
const angle = option('angle');
const proxy = (process.env.https_proxy ?? process.env.HTTPS_PROXY)?.replace(/\/$/, '');
/** Left to load before the moves */
const LOAD_MS = Number(option('wait') ?? 12_000);
/** The servers whose files are fetched here for the page (they refuse its origin) */
const RELAYED = 'https://prd-ign-mut-bat3.s3.sbg.io.cloud.ovh.net/*';
const MAGENTA = '#ff00ff';
/** The last step, the features' colors taken off: magenta expected */
const CONTROL = 'control';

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
  headless: !headed,
  executablePath: process.env.CHROME_PATH ?? '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome',
  args: [
    '--no-sandbox',
    '--enable-unsafe-webgpu',
    '--ignore-gpu-blocklist',
    ...(angle ? [`--use-angle=${angle}`, ...(angle === 'vulkan' ? ['--enable-features=Vulkan'] : [])] : []),
    ...(proxy ? [`--proxy-server=${proxy}`, '--proxy-bypass-list=127.0.0.1'] : []),
  ],
  defaultViewport: { width: 1024, height: 640, deviceScaleFactor: 1 },
});

/** The relayed servers' files fetched here, given to the page with CORS allowed */
const relay = async (session: CDPSession) => {
  session.on('Fetch.requestPaused', async ({ requestId, request }: Protocol.Fetch.RequestPausedEvent) => {
    try {
      const answer = await fetch(request.url);
      const body = Buffer.from(await answer.arrayBuffer()).toString('base64');

      await session.send('Fetch.fulfillRequest', {
        requestId,
        responseCode: answer.status,
        responseHeaders: [
          { name: 'Access-Control-Allow-Origin', value: '*' },
          { name: 'Content-Type', value: answer.headers.get('content-type') ?? 'application/octet-stream' },
        ],
        body,
      });
    } catch {
      await session.send('Fetch.failRequest', { requestId, errorReason: 'Failed' }).catch(() => {});
    }
  });
  await session.send('Fetch.enable', { patterns: [{ urlPattern: RELAYED }] });
};

/** In the page before isard loads: its maps kept (the profiling hook), their 3D Tiles layers made magenta */
const HOOK = `
  window.__isardProfile = true;
  let maps = [];
  Object.defineProperty(window, '__isardMaps', {
    configurable: true,
    get: () => maps,
    set: (next) => {
      maps = next;
      for (const map of next) {
        if (map.__magenta) continue;
        map.__magenta = true;
        const add = map.addTiles3d.bind(map);
        map.addTiles3d = (options) => {
          const layer = add({ ...options, color: '${MAGENTA}' });
          (window.__tiles ??= []).push(layer);
          return layer;
        };
      }
    },
  });
`;

/** Magenta, shaded or not: red and blue alike, green far under them */
const magenta = (r: number, g: number, b: number) =>
  r > 60 && b > 60 && g < 0.35 * Math.min(r, b) && Math.abs(r - b) < 0.2 * Math.max(r, b);

const countMagenta = (png: Buffer) => {
  const { data } = PNG.sync.read(png);
  let count = 0;

  for (let i = 0; i < data.length; i += 4) {
    if (magenta(data[i] ?? 0, data[i + 1] ?? 0, data[i + 2] ?? 0)) count += 1;
  }

  return count;
};

/** The moves, the themes and the stillness the frames are captured through, as `[name, page script]` */
const STEPS: [name: string, script: string][] = [
  ['still', 'new Promise((r) => setTimeout(r, 1500))'],
  ['zoom in', 'map.easeTo({ zoom: start.zoom + 1.5 }, 2500); new Promise((r) => setTimeout(r, 3500))'],
  [
    'pan',
    'map.easeTo({ center: map.unproject([innerWidth * 0.7, innerHeight * 0.5]) }, 2500); new Promise((r) => setTimeout(r, 3500))',
  ],
  ['turn', 'map.easeTo({ bearing: start.bearing + 70 }, 2500); new Promise((r) => setTimeout(r, 3500))'],
  ['zoom out', 'map.easeTo({ zoom: start.zoom - 1 }, 2500); new Promise((r) => setTimeout(r, 3500))'],
  [
    'themes',
    `(async () => {
      const select = document.querySelector('select');
      for (const option of select ? [...select.options, select.options[0]] : []) {
        // The native setter, as a person's choice: React's own tracking of the value sees it change
        Object.getOwnPropertyDescriptor(HTMLSelectElement.prototype, 'value').set.call(select, option.value);
        select.dispatchEvent(new Event('change', { bubbles: true }));
        await new Promise((r) => setTimeout(r, 1500));
      }
    })()`,
  ],
  ['back', 'map.easeTo(start, 2500); new Promise((r) => setTimeout(r, 3500))'],
  // The check's own control: the features' colors taken off, the layer's magenta seen (else the check sees nothing)
  [
    CONTROL,
    `window.__tiles.forEach((layer) => layer.setStyle({ featureColor: undefined }));
    new Promise((r) => setTimeout(r, 1500))`,
  ],
];

const check = async (page: Page, session: CDPSession, kind: string) => {
  const frames: { step: string; count: number }[] = [];
  let step = 'load';

  session.on('Page.screencastFrame', ({ data, sessionId }: Protocol.Page.ScreencastFrameEvent) => {
    const png = Buffer.from(data, 'base64');

    if (saved && !frames.some((f) => f.step === step)) {
      mkdirSync(saved, { recursive: true });
      writeFileSync(join(saved, `${example}-${kind}-${step.replace(/ /g, '-')}.png`), png);
    }
    frames.push({ step, count: countMagenta(png) });
    void session.send('Page.screencastFrameAck', { sessionId }).catch(() => {});
  });
  await page.evaluate('window.start = window.__isardMaps[0].getCamera(); window.map = window.__isardMaps[0]');
  await session.send('Page.startScreencast', { format: 'png', everyNthFrame: 1 });
  for (const [name, script] of STEPS) {
    step = name;
    await page.evaluate(script);
  }
  await session.send('Page.stopScreencast');

  return frames;
};

let failed = false;

for (const kind of renderers) {
  const page = await browser.newPage();
  const session = await page.createCDPSession();
  const errors: string[] = [];

  page.on('pageerror', (error) => errors.push(String(error)));
  await relay(session);
  await page.evaluateOnNewDocument(HOOK);
  // The WebGL2 fallback: WebGPU hidden from the page
  if (kind === 'webgl2') {
    await page.evaluateOnNewDocument("Object.defineProperty(Navigator.prototype, 'gpu', { get: () => undefined })");
  }
  await page.goto(`http://127.0.0.1:${server.port}/examples/${example}/`, { waitUntil: 'load' });
  await page.waitForFunction('window.__isardMaps?.length > 0', { timeout: 60_000 });
  await new Promise((r) => setTimeout(r, LOAD_MS));

  const frames = await check(page, session, kind);
  const bad = frames.filter((f) => f.step !== CONTROL && f.count > tolerance);
  const seen = frames.some((f) => f.step === CONTROL && f.count > 1000);
  const steps = [...new Set(frames.map((f) => f.step))].map((name) => {
    const of = frames.filter((f) => f.step === name);

    return `${name} ${of.length} frames, worst ${Math.max(0, ...of.map((f) => f.count))} px`;
  });

  console.log(`${example} ${kind}: ${frames.length} frames, ${bad.length} with the layer's color (> ${tolerance} px)`);
  console.log(`  ${steps.join('; ')}`);
  if (!seen) console.log("  the control showed no magenta: the layer's color not seen, the check blind");
  if (errors.length > 0) console.log(`  errors: ${errors.join(' | ')}`);
  if (bad.length > 0 || !seen || errors.length > 0) failed = true;
  await page.close();
}

await browser.close();
await server.stop();
process.exit(failed ? 1 : 0);
