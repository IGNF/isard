/**
 * The loading of a vector basemap's style, characterized: `tests/fixtures/vector-style-sources.json` holds what the
 * SDK's `loadStyle` (TypeScript, before the style was loaded in Rust) gave for the styles the visual tests recorded
 * (`tests/visual/fixtures/`: Positron, Liberty, PLAN IGN, the closed network's) and for small styles written here for
 * the edges (tiles given, a TileJSON that is not one, raster sources, no vector source…): the vector source's tiles
 * and deepest level, the raster sources, the layers kept, or the kind of error. The Rust loader
 * (`isard_layers::maplibre_style::load`) is checked against it by `crates/domain/layers/tests/maplibre_style_load.rs`.
 *
 *   bun scripts/test/vector-style-sources-fixture.ts
 *
 * Responses are served from the recorded fixtures; a URL not recorded answers 404.
 */

import { readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { gunzipSync } from 'node:zlib';
import { loadStyle } from '../../packages/typescript/src/cartography/vectortiles/style.ts';
import type { Style } from '../../packages/typescript/src/style/vectorstyle.ts';

const root = join(import.meta.dir, '../..');
const recorded = join(root, 'tests/visual/fixtures');
const FIXTURE = join(root, 'tests/fixtures/vector-style-sources.json');

/** The recorded responses with a body, by URL */
const manifest: Record<string, { url: string; status: number }> = JSON.parse(
  readFileSync(join(recorded, 'manifest.json'), 'utf8'),
);
const bodies = new Map(
  Object.entries(manifest)
    .filter(([, r]) => r.status === 200)
    .map(([hash, r]) => [r.url, join(recorded, `${hash}.gz`)]),
);

globalThis.fetch = Object.assign(
  async (input: string | URL | Request): Promise<Response> => {
    const file = bodies.get(input instanceof Request ? input.url : String(input));

    return file ? new Response(gunzipSync(readFileSync(file))) : new Response(null, { status: 404 });
  },
  { preconnect: () => undefined },
);

const POSITRON = 'https://tiles.openfreemap.org/styles/positron';
const PLANET = 'https://tiles.openfreemap.org/planet';

/** The cases: a style by its URL, or a style written here */
const CASES: { name: string; url?: string; style?: Style }[] = [
  { name: 'Positron', url: POSITRON },
  { name: 'Liberty', url: 'https://tiles.openfreemap.org/styles/liberty' },
  { name: 'PLAN IGN grey', url: 'https://data.geopf.fr/annexes/ressources/vectorTiles/styles/PLAN.IGN/gris.json' },
  {
    name: 'closed network',
    url: 'https://cdn.jsdelivr.net/gh/graffkevin/isard-data@v7/closed-network/styles/standard.json',
  },
  { name: 'a style not recorded', url: 'https://example.com/style.json' },
  { name: 'a TileJSON given as the style', url: PLANET },
  {
    name: 'tiles given, rasters, other layers',
    style: {
      version: 8,
      sources: {
        other: { type: 'vector', tiles: ['https://example.com/other/{z}/{x}/{y}.pbf'] },
        tiles: {
          type: 'vector',
          tiles: ['https://example.com/a/{z}/{x}/{y}.pbf', 'https://b/{z}/{x}/{y}'],
          maxzoom: 12,
        },
        relief: { type: 'raster', tiles: ['https://example.com/relief/{z}/{x}/{y}.png'], tileSize: 256 },
        hills: { type: 'raster', tiles: ['https://example.com/hills/{z}/{x}/{y}.png'], maxzoom: 10 },
        named: { type: 'raster', url: 'https://example.com/raster.json' },
        dem: { type: 'raster-dem', tiles: ['https://example.com/dem/{z}/{x}/{y}.png'] },
      },
      layers: [
        { id: 'background', type: 'background' },
        { id: 'water', type: 'fill', source: 'tiles', 'source-layer': 'water' },
        { id: 'elsewhere', type: 'line', source: 'other', 'source-layer': 'roads' },
        { id: 'relief', type: 'raster', source: 'relief' },
        { id: 'named', type: 'raster', source: 'named' },
        { id: 'shade', type: 'hillshade', source: 'dem' },
        { id: 'labels', type: 'symbol', source: 'tiles', 'source-layer': 'place' },
      ],
    },
  },
  {
    name: 'a TileJSON with its maxzoom, the source naming none',
    style: { version: 8, sources: { t: { type: 'vector', url: PLANET } }, layers: [] },
  },
  {
    name: 'the source own maxzoom before its TileJSON',
    style: { version: 8, sources: { t: { type: 'vector', url: PLANET, maxzoom: 9 } }, layers: [] },
  },
  {
    name: 'a TileJSON that is not one',
    style: { version: 8, sources: { t: { type: 'vector', url: POSITRON } }, layers: [] },
  },
  {
    name: 'no vector source',
    style: {
      version: 8,
      sources: { r: { type: 'raster', tiles: ['https://example.com/{z}/{x}/{y}.png'] } },
      layers: [],
    },
  },
  { name: 'a vector source without tiles', style: { version: 8, sources: { t: { type: 'vector' } }, layers: [] } },
];

/** The kind of an error, as the Rust test names its `LoadError` */
const errorKind = (error: unknown): string => {
  const message = String(error);

  if (message.includes('not a MapLibre style')) return 'not-a-style';
  if (message.includes('not a TileJSON')) return 'not-a-tilejson';
  if (message.includes('has no vector source')) return 'no-vector-source';
  if (message.includes('has no tiles')) return 'no-tiles';
  if (message.includes('HTTP')) return 'fetch';

  throw error;
};

const cases = await Promise.all(
  CASES.map(async ({ name, url, style }) => {
    const input = url ?? style;

    if (input === undefined) throw new Error(`${name}: neither a URL nor a style`);

    const expected = await loadStyle(input).then(
      (loaded) => ({
        tiles: loaded.tiles,
        maxzoom: loaded.maxzoom,
        rasters: Object.entries(loaded.rasters).map(([source, r]) => ({ source, ...r })),
        layers: loaded.style.layers.map((l) => l.id),
      }),
      (error: unknown) => ({ error: errorKind(error) }),
    );

    // A style written here kept as its text, its keys in their order for the Rust test
    return { name, ...(url ? { url } : { style: JSON.stringify(style) }), expected };
  }),
);

writeFileSync(
  FIXTURE,
  `${JSON.stringify(
    {
      about:
        'A vector basemap style loaded: its vector source tiles and deepest level, its raster sources, the layers kept. Written by scripts/test/vector-style-sources-fixture.ts from the SDK loadStyle (TypeScript) before the port to Rust; responses from tests/visual/fixtures, 404 for the others',
      cases,
    },
    null,
    2,
  )}\n`,
);
console.log(`${FIXTURE}: ${cases.length} cases`);
