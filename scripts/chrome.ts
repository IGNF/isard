/**
 * The Chrome the scripts drive. `CHROME_PATH` always wins.
 *
 * - `testChrome()`: the visual tests' Chrome, chrome-headless-shell at `TEST_CHROME`. Their baselines are its pictures
 *   (SwiftShader draws a little differently from one version to the next), the checks run it too: downloaded once
 *   into `~/.cache/isard-chrome` (behind a proxy, through `https_proxy`).
 * - `systemChrome()`: the installed Google Chrome or Chromium, for what draws on the GPU or in a window (perf,
 *   profile, port, thumbnails): a headless shell cannot open a window.
 */
import { existsSync } from 'node:fs';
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
