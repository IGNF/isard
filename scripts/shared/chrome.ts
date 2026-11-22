/**
 * The Chrome the scripts drive. `CHROME_PATH` always wins.
 *
 * - `testChrome()`: the visual tests' Chrome, chrome-headless-shell at `TEST_CHROME`. Their baselines are its pictures
 *   (SwiftShader draws a little differently from one version to the next), the checks run it too: downloaded once
 *   into `~/.cache/isard-chrome` (behind a proxy, through `https_proxy`).
 * - `systemChrome()`: the installed Google Chrome or Chromium, for what draws on the GPU or in a window (perf,
 *   profile, port, thumbnails): a headless shell cannot open a window.
 * - What the scripts give it: `gpuFlags` (ANGLE's backend, `--angle=vulkan`), `proxyFlags` (`https_proxy`),
 *   `HIDE_WEBGPU` (the engine's WebGL2 fallback), `isardFromBuild` (isard from jsDelivr answered by the local build).
 */
import { existsSync, readFileSync } from 'node:fs';
import { homedir } from 'node:os';
import { join } from 'node:path';
import { Browser, computeExecutablePath, detectBrowserPlatform, install } from '@puppeteer/browsers';

/** The visual tests' Chrome: changing it means rewriting the baselines (`bun run test:visual --update`) */
export const TEST_CHROME = '137.0.7151.55';

const cacheDir = join(homedir(), '.cache/isard-chrome');

export const testChrome = async (): Promise<string> => {
  if (process.env.CHROME_PATH) return process.env.CHROME_PATH;

  const options = { browser: Browser.CHROMEHEADLESSSHELL, buildId: TEST_CHROME, cacheDir };
  const path = computeExecutablePath(options);

  if (existsSync(path)) return path;

  const platform = detectBrowserPlatform();

  if (!platform) throw new Error('chrome-headless-shell: no build for this platform, set CHROME_PATH');

  console.log(`Downloading chrome-headless-shell ${TEST_CHROME} into ${cacheDir} (once)…`);

  return (await install({ ...options, platform })).executablePath;
};

const SYSTEM_CHROMES: Partial<Record<NodeJS.Platform, string[]>> = {
  darwin: [
    '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome',
    '/Applications/Chromium.app/Contents/MacOS/Chromium',
  ],
  linux: [
    '/usr/bin/google-chrome',
    '/usr/bin/google-chrome-stable',
    '/usr/bin/chromium',
    '/usr/bin/chromium-browser',
    '/snap/bin/chromium',
  ],
  win32: [
    join(process.env.PROGRAMFILES ?? 'C:\\Program Files', 'Google/Chrome/Application/chrome.exe'),
    join(process.env.LOCALAPPDATA ?? '', 'Google/Chrome/Application/chrome.exe'),
  ],
};

export const systemChrome = (): string => {
  if (process.env.CHROME_PATH) return process.env.CHROME_PATH;

  const path = SYSTEM_CHROMES[process.platform]?.find((candidate) => existsSync(candidate));

  if (!path) throw new Error('No Google Chrome or Chromium found: install one, or set CHROME_PATH');

  return path;
};

/** Chrome's flags to draw through ANGLE's `angle` backend (`--angle=vulkan`: Linux's GL backends give no WebGL2 headless) */
export const gpuFlags = (angle: string | undefined): string[] =>
  angle ? [`--use-angle=${angle}`, ...(angle === 'vulkan' ? ['--enable-features=Vulkan'] : [])] : [];

/** The proxy of `https_proxy`, without the trailing slash it often has (Chrome refuses it) */
export const proxyServer = (process.env.https_proxy ?? process.env.HTTPS_PROXY)?.replace(/\/$/, '');

/** Behind a proxy: the pages' data through it, the local server's pages directly */
export const proxyFlags = (): string[] =>
  proxyServer ? [`--proxy-server=${proxyServer}`, '--proxy-bypass-list=127.0.0.1'] : [];

/** Run in a page before its scripts: WebGPU hidden, the engine takes its WebGL2 fallback */
export const HIDE_WEBGPU = "Object.defineProperty(Navigator.prototype, 'gpu', { get: () => undefined });";

const JSDELIVR_ISARD = /^https:\/\/cdn\.jsdelivr\.net\/npm\/isard@[^/]+\/dist\/([^?]+)/;

/**
 * The answer to a request for isard on jsDelivr (the React Native and Python pages load it from there) from the local
 * build (`dist`: packages/typescript/dist), as `Fetch.fulfillRequest` takes it; undefined for any other URL
 */
export const isardFromBuild = (url: string, dist: string) => {
  const name = JSDELIVR_ISARD.exec(url)?.[1];

  if (name === undefined) return undefined;

  const file = join(dist, name);
  const found = existsSync(file);

  return {
    responseCode: found ? 200 : 404,
    responseHeaders: [
      { name: 'Access-Control-Allow-Origin', value: '*' },
      { name: 'Content-Type', value: file.endsWith('.wasm') ? 'application/wasm' : 'text/javascript' },
    ],
    body: found ? readFileSync(file).toString('base64') : '',
  };
};

/** Chrome's frames unbounded (`--uncapped`): no vertical sync, no frame rate limit, so that a measure tells two builds
 * apart where both would hold the display's rate */
export const uncappedFlags = (uncapped: boolean): string[] =>
  uncapped ? ['--disable-gpu-vsync', '--disable-frame-rate-limit'] : [];
