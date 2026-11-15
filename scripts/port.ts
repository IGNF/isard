/**
 * The examples on both renderers of the engine, WebGPU and its WebGL2 fallback: per example and renderer, the page's
 * errors and a screenshot (`port-<example>-<renderer>.png` in the working directory, a version's `/` as `-`). `bun run
 * build` first: isard where a version loads it from jsDelivr (the React Native pages) is the local build, as in
 * `bun run test:visual`.
 *
 *   bun run port basic relief flood              WebGPU, then the WebGL2 fallback (WebGPU hidden from the page)
 *   bun run port globe --renderer=webgpu         one renderer only
 *   bun run port basic --camera='{"zoom":1.5}'   the camera set once loaded (map.setCamera)
 *   bun run port pointcloud --query='?budget=250000' --size=480x300   a query, a viewport (as `bun run test:visual`)
 *   bun run port relief --angle=vulkan           headless on the GPU through ANGLE's Vulkan (Linux)
 *   bun run port relief --browser=firefox        in Firefox (its own WebGL, the fallback's on Linux), WebGPU turned off
 *                                                by its preference for the fallback; the React Native pages left out
 *
 * Chrome: CHROME_PATH, else the macOS default; Firefox: FIREFOX_PATH, else the macOS default. Behind a proxy,
 * `https_proxy`.
 */
import { existsSync, readFileSync } from 'node:fs';
import { join, normalize } from 'node:path';
import puppeteer, { type Protocol } from 'puppeteer-core';

const root = join(import.meta.dir, '..');
const args = process.argv.slice(2);
const option = (name: string) => args.find((a) => a.startsWith(`--${name}=`))?.slice(name.length + 3);
const examples = args.filter((a) => !a.startsWith('--'));
const renderer = option('renderer');
const renderers = renderer ? [renderer] : ['webgpu', 'webgl2'];
const camera = option('camera');
const angle = option('angle');
const query = option('query') ?? '';
const [width, height] = (option('size') ?? '1024x640').split('x').map(Number);
const proxy = (process.env.https_proxy ?? process.env.HTTPS_PROXY)?.replace(/\/$/, '');
/** Left to load before the screenshot */
const LOAD_MS = Number(option('wait') ?? 8000);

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
const firefox = option('browser') === 'firefox';
const viewport = { width: width ?? 1024, height: height ?? 640, deviceScaleFactor: 1 };

/** Firefox with WebGPU on or off (its preference: a browser without it, as on Linux) */
const launchFirefox = (webgpu: boolean) =>
  puppeteer.launch({
    browser: 'firefox',
    executablePath: process.env.FIREFOX_PATH ?? '/Applications/Firefox.app/Contents/MacOS/firefox',
    extraPrefsFirefox: {
      'dom.webgpu.enabled': webgpu,
      'webgl.force-enabled': true,
      ...(proxy ? { 'network.proxy.type': 1, 'network.proxy.no_proxies_on': '127.0.0.1' } : {}),
    },
    defaultViewport: viewport,
  });
const browser = firefox
  ? undefined
  : await puppeteer.launch({
      executablePath: process.env.CHROME_PATH ?? '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome',
      args: [
        '--no-sandbox',
        '--enable-unsafe-webgpu',
        '--ignore-gpu-blocklist',
        ...(angle ? [`--use-angle=${angle}`, ...(angle === 'vulkan' ? ['--enable-features=Vulkan'] : [])] : []),
        ...(proxy ? [`--proxy-server=${proxy}`, '--proxy-bypass-list=127.0.0.1'] : []),
      ],
      defaultViewport: viewport,
    });
// isard from jsDelivr, in every target (pages and their workers): the local build (Chrome alone: Firefox has no CDP)
const session = await browser?.target().createCDPSession();
const CDN = /^https:\/\/cdn\.jsdelivr\.net\/npm\/isard@[^/]+\/dist\/([^?]+)/;

session?.on('Fetch.requestPaused', ({ requestId, request }: Protocol.Fetch.RequestPausedEvent) => {
  const name = CDN.exec(request.url)?.[1];
  const file = name ? join(root, 'packages/typescript/dist', name) : '';
  const found = file !== '' && existsSync(file);

  session
    .send('Fetch.fulfillRequest', {
      requestId,
      responseCode: found ? 200 : 404,
      responseHeaders: [
        { name: 'Access-Control-Allow-Origin', value: '*' },
        { name: 'Content-Type', value: file.endsWith('.wasm') ? 'application/wasm' : 'text/javascript' },
      ],
      body: found ? readFileSync(file).toString('base64') : '',
    })
    .catch(() => {});
});
await session?.send('Fetch.enable', { patterns: [{ urlPattern: 'https://cdn.jsdelivr.net/npm/isard@*' }] });

for (const example of examples.filter((e) => !(firefox && e.startsWith('react-native/')))) {
  for (const kind of renderers) {
    // Firefox launched for each renderer: WebGPU is a preference of the browser
    const own = firefox ? await launchFirefox(kind === 'webgpu') : undefined;
    const page = await (own ?? browser)?.newPage();

    if (!page) continue;
    const errors: string[] = [];

    // The WebGL2 fallback: WebGPU hidden from the page, the profiling hook keeps its maps (`window.__isardMaps`)
    await page.evaluateOnNewDocument(
      (fallback: boolean) => {
        Reflect.set(globalThis, '__isardProfile', true);
        if (fallback) Object.defineProperty(Navigator.prototype, 'gpu', { get: () => undefined });
      },
      kind === 'webgl2' && !firefox,
    );
    page.on('pageerror', (error) => errors.push(String(error)));
    // The errors, and the WebGL context's (the fallback's misuses, which the browser reports as warnings)
    page.on('console', (message) => {
      if (message.type() === 'error' || message.text().startsWith('WebGL:')) errors.push(message.text());
    });
    await page.goto(`http://127.0.0.1:${server.port}/examples/${example}/${query}`);
    await new Promise((r) => setTimeout(r, LOAD_MS));
    if (camera) {
      await page.evaluate(`window.__isardMaps?.[0]?.setCamera(${camera})`);
      // What the camera opens loading too: `--wait` again when given (data found as the camera stops: LiDAR HD)
      await new Promise((r) => setTimeout(r, option('wait') ? LOAD_MS : 1500));
    }

    const shot: `${string}.png` = `port-${example.replaceAll('/', '-')}-${kind}${firefox ? '-firefox' : ''}.png`;

    await page.screenshot({ path: shot });
    // The renderer the map took: a fallback the page did not ask for shows here
    const drawn = await page.evaluate('window.__isardMaps?.[0]?.renderer').catch(() => undefined);

    console.log(`${example} ${kind}: ${shot}${drawn && drawn !== kind ? ` (drawn through ${drawn})` : ''}`);
    // The same error once, the network's left out (a tile not served is the page's)
    [...new Set(errors.filter((e) => !e.startsWith('Failed to load resource')))].forEach((e) => {
      console.log(`  error: ${e.slice(0, 300)}`);
    });
    await page.close();
    await own?.close();
  }
}

await browser?.close();
server.stop(true);
