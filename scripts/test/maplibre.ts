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
 * A view's camera is its example's first camera (`examples/<name>/main.ts`): keep them in step when an example moves.
 * The IGN's styles do not draw from the fixtures (their sprites and glyphs are not recorded): compare those against
 * main instead.
 */

import { existsSync, mkdirSync } from 'node:fs';
import { join } from 'node:path';
import { chromium } from '@playwright/test';
import { testChrome } from '../shared/chrome.ts';
import { fixtures, intercept } from './visual/fixtures.ts';

const root = join(import.meta.dir, '../..');
const maplibre = join(root, 'apps/bench/node_modules/maplibre-gl/dist');
const OPENFREEMAP = 'https://tiles.openfreemap.org/styles/';

/** A view: its style (an OpenFreeMap style's name, or a URL), its camera and its canvas (CSS pixels) */
interface View {
  style: string;
  center: [lon: number, lat: number];
  zoom: number;
  pitch?: number;
  bearing?: number;
  size?: [width: number, height: number];
}

/** The views compared: the visual cases whose labels come from a basemap, at their example's first camera */
const VIEWS: Record<string, View> = {
  basic: { style: 'positron', center: [2.4358, 48.8427], zoom: 15 },
  vector: { style: 'positron', center: [1.909, 47.902], zoom: 13 },
  'ogc-grid': { style: 'positron', center: [6.962, 50.938], zoom: 15, size: [480, 300] },
  nitf: { style: 'positron', center: [6.643, 44.9], zoom: 13.4 },
  geojson: { style: 'positron', center: [2.39, 48.84], zoom: 10.6 },
  geopackage: { style: 'positron', center: [6.648, 44.9005], zoom: 14.2 },
  lambert93: { style: 'positron', center: [2.317, 48.8595], zoom: 13.2 },
  shapefile: { style: 'positron', center: [4.87, 45.79], zoom: 10.4 },
  mall: { style: 'positron', center: [2.2372, 48.8906], zoom: 17.3, pitch: 58, bearing: -20 },
  'camera-controls': { style: 'liberty', center: [2.3499, 48.853], zoom: 16.5, pitch: 50, bearing: -20 },
  'ortho-city': { style: 'liberty', center: [2.3376, 48.8606], zoom: 16.8, pitch: 55, bearing: 30 },
  trees: { style: 'liberty', center: [2.6615, 48.4045], zoom: 16.3, pitch: 72, bearing: 20 },
  'vector-3d': { style: 'liberty', center: [2.3376, 48.8606], zoom: 16.2, pitch: 65, bearing: 30 },
  'vector-night': { style: 'liberty', center: [2.3322, 48.8705], zoom: 16.4, pitch: 70, bearing: -20 },
  'wind-streets': { style: 'liberty', center: [2.3376, 48.8606], zoom: 16.4, pitch: 55, bearing: 30 },
  xr: { style: 'liberty', center: [2.3488, 48.8534], zoom: 16, pitch: 60, bearing: -20 },
};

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

window.map = new maplibregl.Map(${JSON.stringify(options)});
window.map.once('idle', () => { window.done = true; });
</script></body></html>`;
};

const args = process.argv.slice(2);
const out = args.find((a) => a.startsWith('--out='))?.slice('--out='.length) ?? join(root, 'tests/visual/out/maplibre');
const asked = args.filter((a) => !a.startsWith('--'));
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
const server = Bun.serve({
  port: 0,
  fetch: (request) => {
    const path = new URL(request.url).pathname;

    if (path === '/') return new Response(current ? pageOf(current) : '', { headers: { 'content-type': 'text/html' } });

    const type = path.endsWith('.css') ? 'text/css' : 'text/javascript';

    return new Response(Bun.file(join(maplibre, path)), { headers: { 'content-type': type } });
  },
});
const origin = `http://localhost:${server.port}`;
const browser = await chromium.launch({
  executablePath: await testChrome(),
  headless: true,
  args: [
    '--use-angle=swiftshader',
    '--enable-unsafe-swiftshader',
    '--ignore-gpu-blocklist',
    '--font-render-hinting=none',
  ],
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

  const [width, height] = current.size ?? [640, 400];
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
server.stop();

/** A symbol MapLibre shows, as `queryRenderedFeatures` gives it */
interface SymbolFeature {
  layer: { id: string; type: string };
  properties: Record<string, unknown>;
}
