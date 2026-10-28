/**
 * The examples' pictures for the home screen (`assets/thumbs/<slug>.jpg`): each page as the app shows it, at a phone's
 * width, its panel hidden, in a portrait card's frame (4 / 5). Chrome draws them (puppeteer-core, the machine's
 * Chrome); the data files the pages ask for are read here. Then `bun run examples` lists them.
 *
 *   bun run thumbnails [slug…]   (from apps/mobile; all of them without a slug)
 */

import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import puppeteer from 'puppeteer-core';
import { PAGES } from '../src/generated/examples.ts';
import { exampleHtml } from '../src/page.ts';

const app = resolve(import.meta.dir, '..');
const out = join(app, 'assets/thumbs');
const chrome = process.env.CHROME ?? '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome';
const slugs = process.argv.slice(2).length > 0 ? process.argv.slice(2) : Object.keys(PAGES);
/** Time given to a page to load what it shows (ms) */
const SETTLE_MS = Number(process.env.SETTLE_MS ?? 14_000);

mkdirSync(out, { recursive: true });

const server = Bun.serve({
  hostname: '127.0.0.1',
  port: 0,
  fetch: (request) =>
    new Response(exampleHtml(new URL(request.url).pathname.slice(1)), { headers: { 'content-type': 'text/html' } }),
});
const browser = await puppeteer.launch({
  executablePath: chrome,
  headless: true,
  args: ['--ignore-gpu-blocklist', '--no-sandbox'],
  defaultViewport: { width: 390, height: 488, deviceScaleFactor: 1.5, isMobile: true, hasTouch: true },
});

for (const slug of slugs) {
  const page = await browser.newPage();

  // The app's side of the page: its data files
  await page.exposeFunction('__appFile', (name: string) => readFileSync(join(app, 'assets/files', name), 'base64'));
  await page.evaluateOnNewDocument(() => {
    const page = window as unknown as Record<string, (...args: unknown[]) => unknown>;

    Object.assign(window, {
      ReactNativeWebView: {
        postMessage: async (text: string) => {
          const message = JSON.parse(text);

          if (message.type === 'file') page.__isardReceive?.(message.name, await page.__appFile?.(message.name));
        },
      },
    });
  });
  await page.goto(`http://127.0.0.1:${server.port}/${slug}`, { waitUntil: 'load' });
  await new Promise((done) => setTimeout(done, SETTLE_MS));
  // The map alone
  await page.addStyleTag({
    content: '.panel, .isard-attrib, .isard-ctrl-group, [class^="isard-popup"], #line { display: none !important; }',
  });
  await new Promise((done) => setTimeout(done, 500));
  writeFileSync(join(out, `${slug}.jpg`), await page.screenshot({ type: 'jpeg', quality: 62 }));
  console.log(slug);
  await page.close();
}

await browser.close();
server.stop(true);
