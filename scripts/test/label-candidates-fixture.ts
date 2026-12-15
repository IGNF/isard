/**
 * Writes the label candidates' characterization, `tests/fixtures/label-candidates.json`: what the basemap workers'
 * `labels` job (`packages/typescript/src/cartography/worker/labels.ts`, before slice 16.3) lists for tiles of the
 * `vector-3d` and `vector` examples with their styles (OpenFreeMap's Liberty and Positron): each label's text, place
 * (lon, lat), direction along its line, font, size and the rest of what the page shapes and places it by. Recorded
 * once on the legacy job, then read by the Rust candidates (`crates/domain/layers/tests/label_candidates.rs`).
 *
 *   bun run build && bun scripts/test/label-candidates-fixture.ts
 *
 * The tiles, styles and glyph ranges are files the visual tests recorded (`tests/visual/fixtures/`, found by their URL
 * in the manifest), served to the worker as its `fetch`; a URL not recorded answers 404, as a range of a font the style
 * names but the tests never drew (its characters then measured at the job's average width).
 */

import { readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { gunzipSync } from 'node:zlib';

const root = join(import.meta.dir, '../..');

/** The worker's messages as this script sends and reads them (the worker's own types are checked with the browser's) */
type BasemapRequest = Record<string, unknown>;
type BasemapResponse = { id?: number; labels?: unknown[] };
type StyleLayer = Record<string, unknown>;
const TILES = 'https://tiles.openfreemap.org/planet/20261011_080001_pt/{z}/{x}/{y}.pbf';

/** The tiles listed: their style, address, the zoom the style is evaluated at and whether labels stand on roofs */
const CASES = [
  { example: 'vector-3d', style: 'liberty', tile: [14, 8297, 5634], zoom: 16.2, roofs: true },
  { example: 'vector-3d', style: 'liberty', tile: [14, 8296, 5633], zoom: 14, roofs: false },
  { example: 'vector', style: 'positron', tile: [13, 4149, 2817], zoom: 13, roofs: false },
  { example: 'vector', style: 'liberty', tile: [12, 2074, 1409], zoom: 12.5, roofs: false },
] as const;

const manifest = JSON.parse(readFileSync(join(root, 'tests/visual/fixtures/manifest.json'), 'utf8')) as Record<
  string,
  { url: string; range?: string }
>;
const files = new Map(
  Object.entries(manifest)
    .filter(([, entry]) => entry.range === undefined)
    .map(([key, entry]) => [entry.url, `tests/visual/fixtures/${key}.gz`]),
);
const recorded = (url: string): Uint8Array | undefined => {
  const file = files.get(url);

  return file === undefined ? undefined : gunzipSync(readFileSync(join(root, file)));
};
const posted: BasemapResponse[] = [];

Object.assign(globalThis, {
  fetch: async (input: string | URL | Request) => {
    const url = input instanceof Request ? input.url : String(input);

    if (url.endsWith('.wasm')) {
      const wasm = readFileSync(join(root, 'packages/typescript/src/wasm/isard_vector_tiles_bg.wasm'));

      return new Response(wasm, { headers: { 'content-type': 'application/wasm' } });
    }

    const body = recorded(url);

    return body ? new Response(body) : new Response(null, { status: 404 });
  },
  postMessage: (message: BasemapResponse) => posted.push(message),
});

// Imported by a path the type checker does not follow: the worker's own types are the worker configuration's
const worker = '../../packages/typescript/src/workers/basemap.worker.ts';

await import(worker);

const onmessage = (globalThis as unknown as { onmessage: (e: { data: BasemapRequest }) => Promise<void> }).onmessage;

await onmessage({ data: { type: 'vectorTilesModule', url: 'https://local/isard_vector_tiles_bg.wasm' } });

let ids = 0;
const out = [];

for (const { example, style, tile, zoom, roofs } of CASES) {
  const styleUrl = `https://tiles.openfreemap.org/styles/${style}`;
  const json = JSON.parse(new TextDecoder().decode(recorded(styleUrl))) as { layers: StyleLayer[]; glyphs: string };
  const key = `${style}-${ids}`;
  const [z, x, y] = tile;

  await onmessage({
    data: { type: 'init', key, tiles: TILES, maxzoom: 14, layers: json.layers, glyphs: json.glyphs, workers: 1 },
  });

  const id = ++ids;

  await onmessage({ data: { type: 'labels', id, key, z, x, y, zoom, roofs } as BasemapRequest });

  const answer = posted.find((m) => m.id === id);

  if (!answer?.labels) throw new Error(`${style} ${tile.join('/')}: no labels`);

  out.push({ example, style: styleUrl, tile, zoom, roofs, labels: answer.labels });
}

const fixture = {
  generator: 'scripts/test/label-candidates-fixture.ts',
  job: 'packages/typescript/src/cartography/worker/labels.ts labels (the legacy worker job)',
  tiles: TILES,
  cases: out,
};
const path = join(root, 'tests/fixtures/label-candidates.json');

writeFileSync(path, `${JSON.stringify(fixture, null, 2)}\n`);
console.log(`${path}: ${out.map((c) => `${c.labels.length} labels`).join(', ')}`);
process.exit(0);
