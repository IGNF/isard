/**
 * The examples on both renderers of the engine, WebGPU and its WebGL2 fallback: per example and renderer, the page's
 * errors and a screenshot (`port-<example>-<renderer>.png` in the working directory, a version's `/` as `-`). `bun run
 * build` first: isard where a version loads it from jsDelivr (the React Native pages) is the local build, as in
 * `bun run test:visual`. Not a test: it always exits 0, the pictures are to be looked at.
 *
 *   bun run port basic relief flood              WebGPU, then the WebGL2 fallback (WebGPU hidden from the page)
 *   bun run port globe --renderer=webgpu         one renderer only
 *   bun run port basic --camera='{"zoom":1.5}'   the camera set once loaded (map.setCamera)
 *   bun run port pointcloud --query='?budget=250000' --size=480x300   a query, a viewport (as `bun run test:visual`)
 *   bun run port relief --wait=15000             left longer to load (default 8 s; again after `--camera`)
 *   bun run port relief --angle=vulkan           headless on the GPU through ANGLE's Vulkan (Linux)
 *   bun run port buildings --eval='map.pickSurface([512, 320])'   a value of the page printed once loaded (`map`:
 *                                                the first map; a promise awaited), after the screenshot
 *   bun run port relief --browser=firefox        in Firefox (its own WebGL, the fallback's on Linux), WebGPU turned off
 *                                                by its preference for the fallback; the React Native pages left out
 *
 * Reading the output: a line per example and renderer as it is taken, then a summary.
 *
 *   basic webgpu: port-basic-webgpu.png
 *   basic webgl2: port-basic-webgl2.png (drawn through webgpu)      the map took another renderer than asked
 *     error: …                                                      the page's errors and WebGL's warnings, each once
 *
 * Chrome: CHROME_PATH, else the installed one (`chrome.ts`); Firefox: FIREFOX_PATH, else the macOS default. Behind a
 * proxy, `https_proxy`.
 */
import { join } from 'node:path';
import puppeteer, { type Browser, type Protocol } from 'puppeteer-core';
import { readArgs, sizeOption } from '../shared/args.ts';
import { gpuFlags, HIDE_WEBGPU, isardFromBuild, proxyFlags, proxyServer, systemChrome } from '../shared/chrome.ts';
import { serveFiles } from '../shared/server.ts';

const root = join(import.meta.dir, '../..');
const args = readArgs();
const renderer = args.option('renderer');
const renderers = renderer ? [renderer] : ['webgpu', 'webgl2'];
const camera = args.option('camera');
const evaluated = args.option('eval');
const query = args.option('query') ?? '';
const [width, height] = sizeOption(args.option('size'), [1024, 640]);
const viewport = { width, height, deviceScaleFactor: 1 };
const firefox = args.option('browser') === 'firefox';
/** Left to load before the screenshot */
const LOAD_MS = Number(args.option('wait') ?? 8000);
/** Left after `--camera` for what it opens to load: `--wait` again when given (data found as the camera stops) */
const CAMERA_MS = args.option('wait') ? LOAD_MS : 1500;
// Firefox has no CDP: isard cannot be answered from the local build there
const examples = args.named.filter((e) => !(firefox && e.startsWith('react-native/')));

/** What a page gave on a renderer */
interface Taken {
  example: string;
  kind: string;
  shot: string;
  /** The renderer the map took, when not the one asked for */
  other?: string;
  /** What `--eval` gave, as JSON */
  value?: string;
  errors: string[];
}

/** Firefox with WebGPU on or off (its preference: a browser without it, as on Linux) */
const launchFirefox = (webgpu: boolean) =>
  puppeteer.launch({
    browser: 'firefox',
    executablePath: process.env.FIREFOX_PATH ?? '/Applications/Firefox.app/Contents/MacOS/firefox',
    extraPrefsFirefox: {
      'dom.webgpu.enabled': webgpu,
      'webgl.force-enabled': true,
      ...(proxyServer ? { 'network.proxy.type': 1, 'network.proxy.no_proxies_on': '127.0.0.1' } : {}),
    },
    defaultViewport: viewport,
  });

/** Chrome with isard from jsDelivr answered by the local build, in every target (pages and their workers) */
const launchChrome = async () => {
  const browser = await puppeteer.launch({
    executablePath: systemChrome(),
    args: [
      '--no-sandbox',
      '--enable-unsafe-webgpu',
      '--ignore-gpu-blocklist',
      ...gpuFlags(args.option('angle')),
      ...proxyFlags(),
    ],
    defaultViewport: viewport,
  });
  const session = await browser.target().createCDPSession();
  const dist = join(root, 'packages/typescript/dist');

  session.on('Fetch.requestPaused', ({ requestId, request }: Protocol.Fetch.RequestPausedEvent) => {
    const answer = isardFromBuild(request.url, dist) ?? {
      responseCode: 404,
      responseHeaders: [{ name: 'Access-Control-Allow-Origin', value: '*' }],
      body: '',
    };

    session.send('Fetch.fulfillRequest', { requestId, ...answer }).catch(() => {});
  });
  await session.send('Fetch.enable', { patterns: [{ urlPattern: 'https://cdn.jsdelivr.net/npm/isard@*' }] });

  return browser;
};

/** `example` drawn on `kind` in `browser`, its screenshot written */
const take = async (browser: Browser, origin: string, example: string, kind: string): Promise<Taken> => {
  const page = await browser.newPage();
  const errors: string[] = [];

  // The profiling hook keeps the page's maps (`window.__isardMaps`); on Chrome's fallback, WebGPU hidden
  await page.evaluateOnNewDocument(
    `Reflect.set(globalThis, '__isardProfile', true);${kind === 'webgl2' && !firefox ? HIDE_WEBGPU : ''}`,
  );
  page.on('pageerror', (error) => errors.push(String(error)));
  // The errors, and the WebGL context's (the fallback's misuses, which the browser reports as warnings)
  page.on('console', (message) => {
    if (message.type() === 'error' || message.text().startsWith('WebGL:')) errors.push(message.text());
  });
  await page.goto(`${origin}/examples/${example}/${query}`);
  await Bun.sleep(LOAD_MS);
  if (camera) {
    await page.evaluate(`window.__isardMaps?.[0]?.setCamera(${camera})`);
    await Bun.sleep(CAMERA_MS);
  }

  const shot: `${string}.png` = `port-${example.replaceAll('/', '-')}-${kind}${firefox ? '-firefox' : ''}.png`;

  await page.screenshot({ path: shot });

  // The renderer the map took: a fallback the page did not ask for shows here
  const drawn: unknown = await page.evaluate('window.__isardMaps?.[0]?.renderer').catch(() => undefined);
  const value = evaluated
    ? await page
        .evaluate(
          `(async () => { const map = window.__isardMaps?.[0]; return JSON.stringify(await (${evaluated})); })()`,
        )
        .then(String)
        .catch((error: unknown) => `thrown: ${String(error)}`)
    : undefined;

  await page.close();

  return {
    example,
    kind,
    shot,
    ...(typeof drawn === 'string' && drawn !== kind ? { other: drawn } : {}),
    ...(value === undefined ? {} : { value }),
    // The same error once, the network's left out (a tile not served is the page's)
    errors: [...new Set(errors.filter((e) => !e.startsWith('Failed to load resource')))],
  };
};

const print = ({ example, kind, shot, other, value, errors }: Taken) => {
  console.log(`${example} ${kind}: ${shot}${other ? ` (drawn through ${other})` : ''}`);
  if (value !== undefined) console.log(`  --eval: ${value}`);
  errors.forEach((e) => {
    console.log(`  error: ${e.slice(0, 300)}`);
  });
};

/** What to look at: the pictures, the pages with errors, the maps on another renderer than asked */
const summary = (taken: Taken[]) => {
  const withErrors = taken.filter((t) => t.errors.length);
  const other = taken.filter((t) => t.other);

  return [
    '',
    `${taken.length} screenshots (port-*.png here): compare each example's renderers side by side`,
    ...(withErrors.length
      ? [`  ${withErrors.length} with errors: ${withErrors.map((t) => `${t.example} ${t.kind}`).join(', ')}`]
      : ['  no page error']),
    ...(other.length
      ? [`  ${other.length} on another renderer: ${other.map((t) => `${t.example} ${t.kind}→${t.other}`).join(', ')}`]
      : []),
  ].join('\n');
};

const { origin, stop } = serveFiles(root);
const chrome = firefox ? undefined : await launchChrome();
const taken: Taken[] = [];

for (const example of examples) {
  for (const kind of renderers) {
    // Firefox launched for each renderer: WebGPU is a preference of the browser
    const own = firefox ? await launchFirefox(kind === 'webgpu') : undefined;
    const browser = own ?? chrome;

    if (!browser) continue;

    const result = await take(browser, origin, example, kind);

    taken.push(result);
    print(result);
    await own?.close();
  }
}

if (taken.length) console.log(summary(taken));
await chrome?.close();
stop();
