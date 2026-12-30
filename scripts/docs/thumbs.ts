/**
 * The thumbnails of the examples' gallery (`docs/public/thumbs/<slug>.webp`): each example's page opened in headless
 * Chrome over the network (its live data, no fixtures), its map captured once its requests have settled, at half its
 * size. Committed: `bun run docs:thumbs` makes the missing ones, `bun run docs:thumbs <slug>…` remakes those (an
 * example changed), `--all` remakes every one. Needs the examples built (`bun run build`). Exits 1 when one failed, or
 * when a name given is no example of the gallery or is not built. Behind a proxy, `https_proxy`.
 */
import { existsSync, mkdirSync, readdirSync } from 'node:fs';
import { join } from 'node:path';
import puppeteer from 'puppeteer-core';
import { EXAMPLES } from '../../docs/examples/catalog.ts';
import { readArgs } from '../shared/args.ts';
import { gpuFlags, proxyFlags, systemChrome } from '../shared/chrome.ts';
import { serveFiles } from '../shared/server.ts';

const root = join(import.meta.dir, '../..');
const out = join(root, 'docs/public/thumbs');
/** The page's size, the thumbnail half of it */
const [WIDTH, HEIGHT] = [640, 400];
/** Longest an example may take to settle (ms), and the quiet time that says it has (`QUIET_MS` for a slow one) */
const TIMEOUT_MS = 60_000;
const QUIET_MS = Number(process.env.QUIET_MS ?? 2500);

const { named, has } = readArgs();
const all = has('all');
const built = new Set(readdirSync(join(root, 'examples/dist')));
const unknown = named.filter((slug) => !EXAMPLES.some((e) => e.slug === slug));
const notBuilt = named.filter((slug) => !unknown.includes(slug) && !built.has(slug));

if (unknown.length) {
  console.error(`Not in docs/examples/catalog.ts: ${unknown.join(', ')}`);
  process.exit(1);
}
if (notBuilt.length) {
  console.error(`Not built: ${notBuilt.join(', ')} (bun run build)`);
  process.exit(1);
}

const wanted = EXAMPLES.map((e) => e.slug).filter(
  (slug) =>
    built.has(slug) && (named.length > 0 ? named.includes(slug) : all || !existsSync(join(out, `${slug}.webp`))),
);

mkdirSync(out, { recursive: true });

// The repository's files: the examples at /examples/
const { origin, stop } = serveFiles(root);
const browser = await puppeteer.launch({
  executablePath: systemChrome(),
  headless: true,
  args: [
    ...gpuFlags(undefined),
    '--ignore-gpu-blocklist',
    '--hide-scrollbars',
    `--window-size=${WIDTH},${HEIGHT}`,
    ...proxyFlags(),
  ],
  defaultViewport: { width: WIDTH, height: HEIGHT, deviceScaleFactor: 1 },
});

for (const slug of wanted) {
  const page = await browser.newPage();
  let pending = 0;
  let last = Date.now();

  page.on('request', () => {
    pending += 1;
    last = Date.now();
  });
  const settled = () => {
    pending = Math.max(0, pending - 1);
    last = Date.now();
  };

  page.on('requestfinished', settled);
  page.on('requestfailed', settled);

  const start = Date.now();

  try {
    await page.goto(`${origin}/examples/${slug}/`, { waitUntil: 'load', timeout: TIMEOUT_MS });
    await page.waitForSelector('#map canvas', { timeout: TIMEOUT_MS });
    while (Date.now() - start < TIMEOUT_MS && (pending > 0 || Date.now() - last < QUIET_MS)) {
      await Bun.sleep(250);
    }
    // The panel and the controls stay out of the thumbnail: the map alone
    await page.addStyleTag({
      content: '.panel, .failure, .arrow, [class*="isard-ctrl"], [class*="isard-popup"] { display: none !important; }',
    });
    await page.evaluate('new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r)))');
    await page.screenshot({
      path: `${join(out, slug)}.webp`,
      type: 'webp',
      quality: 72,
      clip: { x: 0, y: 0, width: WIDTH, height: HEIGHT, scale: 0.5 },
    });
    console.log(`${slug}: ${((Date.now() - start) / 1000).toFixed(1)} s`);
  } catch (error) {
    console.error(`${slug}: failed (${error instanceof Error ? error.message : String(error)})`);
    process.exitCode = 1;
  } finally {
    await page.close();
  }
}

await browser.close();
stop();
