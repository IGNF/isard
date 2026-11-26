/**
 * The examples drawn by the engine through WebGPU: per example, the page's errors and a screenshot
 * (`port-<example>.png` in the working directory, a version's `/` as `-`). `bun run build` first: isard where a
 * version loads it from jsDelivr (the React Native pages) is the local build, as in `bun run test:visual`. Not a test: it always exits 0, the pictures are to be looked at.
 *
 *   bun run port basic relief flood              each example in turn
 *   bun run port basic --camera='{"zoom":1.5}'   the camera set once loaded (map.setCamera)
 *   bun run port pointcloud --query='?budget=250000' --size=480x300   a query, a viewport (as `bun run test:visual`)
 *   bun run port relief --wait=15000             left longer to load (default 8 s; again after `--camera`)
 *   bun run port relief --angle=vulkan           headless on the GPU through ANGLE's Vulkan (Linux)
 *   bun run port buildings --eval='map.pickSurface([512, 320])'   a value of the page printed once loaded (`map`:
 *                                                the first map; a promise awaited), after the screenshot
 *   bun run port relief --browser=firefox        in Firefox (its WebGPU turned on by its preference), the React
 *                                                Native pages left out (`port-<example>-firefox.png`)
 *
 * Reading the output: a line per example as it is taken, then a summary.
 *
 *   basic: port-basic.png
 *     error: …                                                      the page's errors, each once
 *
 * Chrome: CHROME_PATH, else the installed one (`chrome.ts`); Firefox: FIREFOX_PATH, else the macOS default. Behind a
 * proxy, `https_proxy`.
 */
import { join } from 'node:path';
import puppeteer, { type Browser, type Protocol } from 'puppeteer-core';
import { readArgs, sizeOption } from '../shared/args.ts';
import { gpuFlags, isardFromBuild, proxyFlags, proxyServer, systemChrome } from '../shared/chrome.ts';
import { serveFiles } from '../shared/server.ts';

const root = join(import.meta.dir, '../..');
const args = readArgs();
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

/** What a page gave */
interface Taken {
  example: string;
  shot: string;
  /** What `--eval` gave, as JSON */
  value?: string;
  errors: string[];
}

/** Firefox with WebGPU turned on (its preference) */
const launchFirefox = () =>
  puppeteer.launch({
    browser: 'firefox',
    executablePath: process.env.FIREFOX_PATH ?? '/Applications/Firefox.app/Contents/MacOS/firefox',
    extraPrefsFirefox: {
      'dom.webgpu.enabled': true,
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

/** `example` drawn in `browser`, its screenshot written */
const take = async (browser: Browser, origin: string, example: string): Promise<Taken> => {
  const page = await browser.newPage();
  const errors: string[] = [];

  // The profiling hook keeps the page's maps (`window.__isardMaps`)
  await page.evaluateOnNewDocument(`Reflect.set(globalThis, '__isardProfile', true);`);
  page.on('pageerror', (error) => errors.push(String(error)));
  page.on('console', (message) => {
    if (message.type() === 'error') errors.push(message.text());
  });
  await page.goto(`${origin}/examples/${example}/${query}`);
  await Bun.sleep(LOAD_MS);
  if (camera) {
    await page.evaluate(`window.__isardMaps?.[0]?.setCamera(${camera})`);
    await Bun.sleep(CAMERA_MS);
  }

  const shot: `${string}.png` = `port-${example.replaceAll('/', '-')}${firefox ? '-firefox' : ''}.png`;

  await page.screenshot({ path: shot });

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
    shot,
    ...(value === undefined ? {} : { value }),
    // The same error once, the network's left out (a tile not served is the page's)
    errors: [...new Set(errors.filter((e) => !e.startsWith('Failed to load resource')))],
  };
};

const print = ({ example, shot, value, errors }: Taken) => {
  console.log(`${example}: ${shot}`);
  if (value !== undefined) console.log(`  --eval: ${value}`);
  errors.forEach((e) => {
    console.log(`  error: ${e.slice(0, 300)}`);
  });
};

/** What to look at: the pictures, the pages with errors */
const summary = (taken: Taken[]) => {
  const withErrors = taken.filter((t) => t.errors.length);

  return [
    '',
    `${taken.length} screenshots (port-*.png here): compare each with main's`,
    ...(withErrors.length
      ? [`  ${withErrors.length} with errors: ${withErrors.map((t) => t.example).join(', ')}`]
      : ['  no page error']),
  ].join('\n');
};

const { origin, stop } = serveFiles(root);
const browser = firefox ? await launchFirefox() : await launchChrome();
const taken: Taken[] = [];

for (const example of examples) {
  const result = await take(browser, origin, example);

  taken.push(result);
  print(result);
}

if (taken.length) console.log(summary(taken));
await browser.close();
stop();
