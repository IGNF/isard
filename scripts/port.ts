/**
 * Where the engine on wgpu stands on the examples (#146), while it is ported: per example and renderer, the page's
 * errors, the methods of the WebGL2 engine it does not have yet (`window.__isardMissing`) and a screenshot
 * (`port-<example>-<renderer>.png` in the working directory). `bun run build` first.
 *
 *   bun run port basic relief flood              WebGPU, then the WebGL2 fallback (WebGPU hidden from the page)
 *   bun run port globe --renderer=webgpu         one renderer only
 *   bun run port basic --camera='{"zoom":1.5}'   the camera set once loaded (map.setCamera)
 *   bun run port pointcloud --query='?budget=250000' --size=480x300   a query, a viewport (as `bun run test:visual`)
 *   bun run port relief --angle=vulkan           headless on the GPU through ANGLE's Vulkan (Linux)
 *
 * Chrome: CHROME_PATH, else the macOS default. Behind a proxy, `https_proxy`.
 */
import { join, normalize } from 'node:path';
import puppeteer from 'puppeteer-core';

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
const browser = await puppeteer.launch({
  executablePath: process.env.CHROME_PATH ?? '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome',
  args: [
    '--no-sandbox',
    '--enable-unsafe-webgpu',
    '--ignore-gpu-blocklist',
    ...(angle ? [`--use-angle=${angle}`, ...(angle === 'vulkan' ? ['--enable-features=Vulkan'] : [])] : []),
    ...(proxy ? [`--proxy-server=${proxy}`, '--proxy-bypass-list=127.0.0.1'] : []),
  ],
  defaultViewport: { width: width ?? 1024, height: height ?? 640, deviceScaleFactor: 1 },
});

for (const example of examples) {
  for (const kind of renderers) {
    const page = await browser.newPage();
    const errors: string[] = [];

    // The WebGL2 fallback: WebGPU hidden from the page, the profiling hook keeps its maps (`window.__isardMaps`)
    await page.evaluateOnNewDocument((fallback: boolean) => {
      Reflect.set(globalThis, '__isardProfile', true);
      if (fallback) Object.defineProperty(Navigator.prototype, 'gpu', { get: () => undefined });
    }, kind === 'webgl2');
    page.on('pageerror', (error) => errors.push(String(error)));
    // The errors, and the WebGL context's (the fallback's misuses, which the browser reports as warnings)
    page.on('console', (message) => {
      if (message.type() === 'error' || message.text().startsWith('WebGL:')) errors.push(message.text());
    });
    await page.goto(`http://127.0.0.1:${server.port}/examples/${example}/${query}`);
    await new Promise((r) => setTimeout(r, LOAD_MS));
    if (camera) {
      await page.evaluate(`window.__isardMaps?.[0]?.setCamera(${camera})`);
      await new Promise((r) => setTimeout(r, 1500));
    }

    const missing: unknown = await page.evaluate('window.__isardMissing ?? []');
    const shot: `${string}.png` = `port-${example}-${kind}.png`;

    await page.screenshot({ path: shot });
    console.log(`${example} ${kind}: ${shot}`);
    console.log(`  missing: ${Array.isArray(missing) && missing.length ? missing.join(', ') : 'none'}`);
    // The same error once, the network's left out (a tile not served is the page's)
    [...new Set(errors.filter((e) => !e.startsWith('Failed to load resource')))].forEach((e) => {
      console.log(`  error: ${e.slice(0, 300)}`);
    });
    await page.close();
  }
}

await browser.close();
server.stop(true);
