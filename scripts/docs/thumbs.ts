/**
 * The thumbnails of the examples' gallery (`docs/public/thumbs/<slug>.webp`): each example's page opened in headless
 * Chrome over the network (its live data, no fixtures), its map captured once its requests have settled, at half its
 * size. Committed: `bun run docs:thumbs` makes the missing ones, `bun run docs:thumbs <slug>…` remakes those (an
 * example changed), `--all` remakes every one. Needs the examples built (`bun run build`).
 */
import { existsSync, mkdirSync, readdirSync } from 'node:fs';
import { join } from 'node:path';
import puppeteer from 'puppeteer-core';
import { EXAMPLES } from '../../docs/examples/catalog.ts';
import { systemChrome } from '../shared/chrome.ts';
import { serveFiles } from '../shared/server.ts';

const root = join(import.meta.dir, '../..');
const out = join(root, 'docs/public/thumbs');
/** The page's size, the thumbnail half of it */
const [WIDTH, HEIGHT] = [640, 400];
/** Longest an example may take to settle (ms), and the quiet time that says it has (`QUIET_MS` for a slow one) */
const TIMEOUT_MS = 60_000;
const QUIET_MS = Number(process.env.QUIET_MS ?? 2500);

const args = process.argv.slice(2);
const all = args.includes('--all');
const named = args.filter((a) => !a.startsWith('--'));
const built = new Set(readdirSync(join(root, 'examples/dist')));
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
  args: ['--enable-unsafe-webgpu', '--ignore-gpu-blocklist', '--hide-scrollbars', `--window-size=${WIDTH},${HEIGHT}`],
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
    console.log(`${slug}: failed (${error instanceof Error ? error.message : String(error)})`);
  } finally {
    await page.close();
  }
}

await browser.close();
stop();
