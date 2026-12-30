/**
 * The visual tests' views drawn by MapLibre GL JS, the reference for the basemaps' labels: the same style, the same
 * camera, the same canvas size and the same recorded tiles (`tests/visual/fixtures`, served by the visual tests' own
 * interception), so that a label isard shows or loses can be checked against what MapLibre does with the same data.
 * Each view gives `<out>/<name>-maplibre.png` and the list of the symbols MapLibre shows (`queryRenderedFeatures`).
 *
 *   bun run compare:maplibre                       every view below, pictures in tests/visual/out/maplibre/
 *   bun run compare:maplibre ogc-grid basic        only these
 *   bun run compare:maplibre --out=/tmp/x nitf     pictures elsewhere
 *
 * Put the picture next to isard's (`tests/visual/out/visual.playwright.ts-<name>/<name>-actual.png`, after a
 * `bun run test:visual <name>`). MapLibre comes from the benchmark's dependencies (`apps/bench`, `bun install` there).
 * The views and their cameras: `maplibre-views.ts`.
 */

import { existsSync, mkdirSync } from 'node:fs';
import { join } from 'node:path';
import { chromium } from '@playwright/test';
import { readArgs } from '../shared/args.ts';
import { testChrome, testChromeFlags } from '../shared/chrome.ts';
import { serveFiles } from '../shared/server.ts';
import { VIEWS, type View } from './maplibre-views.ts';
import { HEIGHT, VIEWPORTS, WIDTH } from './visual/cases.ts';
import { fixtures, intercept } from './visual/fixtures.ts';

const root = join(import.meta.dir, '../..');
const maplibre = join(root, 'apps/bench/node_modules/maplibre-gl/dist');
const OPENFREEMAP = 'https://tiles.openfreemap.org/styles/';

/** The page drawing one view: MapLibre without fades, its drawing kept for the screenshot, `done` once idle */
const pageOf = (view: View): string => {
  const style = view.style.startsWith('http') ? view.style : OPENFREEMAP + view.style;
  const options = {
    container: 'map',
    style,
    center: view.center,
    zoom: view.zoom,
    pitch: view.pitch ?? 0,
    bearing: view.bearing ?? 0,
    maxPitch: 85,
    attributionControl: false,
    fadeDuration: 0,
    canvasContextAttributes: { preserveDrawingBuffer: true },
  };

  return `<!doctype html><html><head><meta charset="utf-8">
<link rel="stylesheet" href="/maplibre-gl.css"><style>html, body, #map { margin: 0; width: 100%; height: 100% }</style>
</head><body><div id="map"></div><script type="module">
import * as maplibregl from '/maplibre-gl.mjs';

const options = ${JSON.stringify(options)};
const style = await (await fetch(options.style)).json();

// The IGN's styles give their source's tiles and a description of it, which is not recorded: its tiles, and their
// deepest level isard asks for (vector-style-sources.json), are enough
Object.values(style.sources).forEach((source) => {
  if (!source.tiles || !source.url) return;
  delete source.url;
  source.maxzoom = 14;
});
window.map = new maplibregl.Map({
  ...options,
  style,
  // A family without its weight: the regular one, as isard asks for it (label_font) and as it is recorded
  transformRequest: (url) => ({ url: url.replace('Sans Pro/', 'Sans Pro Regular/').replace('Sans%20Pro/', 'Sans%20Pro%20Regular/') }),
});
window.map.once('idle', () => { window.done = true; });
</script></body></html>`;
};

const { named: asked, option } = readArgs();
const out = option('out') ?? join(root, 'tests/visual/out/maplibre');
const unknown = asked.filter((name) => !(name in VIEWS));

if (!existsSync(maplibre)) {
  console.error(`MapLibre is not installed: run \`bun install\` in apps/bench (${maplibre})`);
  process.exit(1);
}
if (unknown.length > 0) {
  console.error(`Unknown views: ${unknown.join(', ')}. Known: ${Object.keys(VIEWS).join(', ')}`);
  process.exit(1);
}
mkdirSync(out, { recursive: true });

// One server for the page and MapLibre's files; the page it serves is the view being drawn
let current: View | undefined;
const { origin, stop } = serveFiles(maplibre, {
  route: (path) =>
    path === '/' && current ? new Response(pageOf(current), { headers: { 'content-type': 'text/html' } }) : undefined,
});
const browser = await chromium.launch({
  executablePath: await testChrome(),
  headless: true,
  args: testChromeFlags(WIDTH, HEIGHT),
});
// The tiles, styles, glyphs and sprites from the visual tests' recordings, never the network
const traffic = await intercept(
  browser,
  origin,
  join(root, 'packages/typescript/dist'),
  fixtures(join(root, 'tests/visual/fixtures'), false),
);

for (const name of asked.length > 0 ? asked : Object.keys(VIEWS)) {
  current = VIEWS[name];
  if (!current) continue;

  // The picture isard's is taken at
  const [width, height] = VIEWPORTS[name] ?? [WIDTH, HEIGHT];
  const context = await browser.newContext({ viewport: { width, height }, deviceScaleFactor: 1 });
  const page = await context.newPage();

  page.on('pageerror', (error) => console.log(`  ${name}: ${error}`));
  await page.goto(origin);

  const idle = await page
    .waitForFunction('window.done === true', undefined, { timeout: 20_000 })
    .then(() => true)
    .catch(() => false);

  // The labels' placement runs on the frames after idle
  await page.waitForTimeout(500);

  const shown = await page.evaluate(() => {
    const map = (globalThis as unknown as { map: { queryRenderedFeatures: () => SymbolFeature[] } }).map;
    const names = map
      .queryRenderedFeatures()
      .filter((feature) => feature.layer.type === 'symbol')
      .map((feature) => `${feature.layer.id}: ${feature.properties.name ?? feature.properties.ref ?? ''}`);

    return [...new Set(names)].sort();
  });
  const picture = join(out, `${name}-maplibre.png`);

  await page.screenshot({ path: picture });
  console.log(`${name}: ${picture}${idle ? '' : ' (not idle after 20 s: drawn as it was)'}`);
  if (traffic.missing.size > 0) console.log(`  not recorded: ${[...traffic.missing].slice(0, 3).join(', ')}`);
  console.log(shown.map((line) => `  ${line}`).join('\n'));
  await context.close();
}

await browser.close();
stop();

/** A symbol MapLibre shows, as `queryRenderedFeatures` gives it */
interface SymbolFeature {
  layer: { id: string; type: string };
  properties: Record<string, unknown>;
}
