/**
 * Writes the tile matrix sets' fixture (`tests/fixtures/tile-matrix-sets.json`): real WMTS capabilities
 * (`tests/fixtures/services/wmts-capabilities.xml`, the Géoplateforme's), OGC's official 2D Tile Matrix Sets in JSON
 * (`tests/fixtures/tile-matrix-sets/`, from https://schemas.opengis.net/tms/2.0/json/examples/tilematrixset/) and OGC
 * API - Tiles tilesets, with the grids they give.
 *
 * Where each matrix is (its resolution, its origin, its sizes, a layer's limits and bounds) comes from other tools
 * (`tests/fixtures/tile-matrix-sets/reference.json`, made by `scripts/test/tile-matrix-sets-reference.py`), never from isard.
 * The rest (the URL templates, the levels, the names, the errors) is recorded from isard's reader: the diff of a run says what
 * moved, not whether it is right.
 *
 *   bun scripts/test/tile-matrix-sets-fixture.ts   (after `bun run build`: the services module)
 *
 * Read by `packages/typescript/test/cartography/tile-matrix-sets.test.ts` and
 * `bindings/services/tests/tile_matrix_sets.rs`. A matrix without a width or a height (unbounded) has none written.
 */

import { readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';

const root = join(import.meta.dir, '../..');
const read = (file: string) => readFileSync(join(root, 'tests/fixtures', file), 'utf8');
// The SDK's readers, imported by their path: the scripts' types know no DOM, which the SDK's loader names
const sdk = join(root, 'packages/typescript/src');
const { servicesModule, setServicesUrl } = await import(join(sdk, 'services/module.ts'));
const { ogcMapTiles, ogcTiles, parseTileMatrixSet, parseWmtsGrid } = await import(
  join(sdk, 'generated/services/services.ts')
);

setServicesUrl(new URL(join(sdk, 'generated/wasm/isard_services_bg.wasm'), 'file://'));
await servicesModule();

/** A value as JSON writes it, an unbounded size left out */
const plain = (value: unknown): unknown =>
  JSON.parse(JSON.stringify(value, (_, v: unknown) => (v === Number.POSITIVE_INFINITY ? undefined : v)));

/** What a reading gives: its result, or the message it throws */
interface Matrix {
  id: string;
  [member: string]: unknown;
}
interface Grid {
  name: string;
  matrices: Matrix[];
  [member: string]: unknown;
}
const isGrid = (value: unknown): value is Grid =>
  typeof value === 'object' && value !== null && 'matrices' in value && 'name' in value;
const { sets }: { sets: Record<string, { matrices: Record<string, Omit<Matrix, 'id'>>; bounds?: number[] }> } =
  JSON.parse(read('tile-matrix-sets/reference.json'));

/** EPSG_4326's matrix, by hand: the world's 360° in two tiles of 256 pixels, from 180° W and 90° N */
const BY_HAND: typeof sets = { q: { matrices: { '0': { resolution: 360 / 512, origin: [-180, 90] } } } };

/** A grid placed as the reference places it: of what isard read, only what no other tool was asked for is kept */
const placed = (grid: Grid): Grid => {
  const reference = BY_HAND[grid.name] ?? sets[grid.name];

  return {
    ...grid,
    matrices: grid.matrices.map((matrix) => {
      const outside = reference?.matrices[matrix.id];

      if (!outside) throw new Error(`${grid.name}, matrix ${matrix.id}: not in the reference`);

      // A size the case left out stays out
      return { ...matrix, ...Object.fromEntries(Object.entries(outside).filter(([key]) => key in matrix)) };
    }),
    ...(reference?.bounds ? { bounds: reference.bounds } : {}),
  };
};

/** What a reading gave, its grids placed by the reference */
const expectedOf = (value: unknown): unknown => {
  const read = plain(value);

  if (isGrid(read)) return placed(read);
  if (typeof read === 'object' && read !== null && 'grid' in read && isGrid(read.grid))
    return { ...read, grid: placed(read.grid) };

  return read;
};

/** What isard gives for a case, or its error; a grid the reference lacks is this script's error, and stops it */
const outcome = async (reading: () => Promise<unknown> | unknown) => {
  let value: unknown;

  try {
    value = await reading();
  } catch (error) {
    return { error: (error as Error).message };
  }

  return { expected: expectedOf(value) };
};

/** EPSG:4326's corners latitude first, and a layer without limits */
const EPSG_4326 = `<?xml version="1.0"?>
<Capabilities xmlns="http://www.opengis.net/wmts/1.0" xmlns:ows="http://www.opengis.net/ows/1.1"><Contents>
<Layer><ows:Identifier>a</ows:Identifier><TileMatrixSetLink><TileMatrixSet>q</TileMatrixSet></TileMatrixSetLink></Layer>
<TileMatrixSet><ows:Identifier>q</ows:Identifier><ows:SupportedCRS>urn:ogc:def:crs:EPSG::4326</ows:SupportedCRS>
<TileMatrix><ows:Identifier>0</ows:Identifier><ScaleDenominator>279541132.0143588675418869</ScaleDenominator>
<TopLeftCorner>90 -180</TopLeftCorner><TileWidth>256</TileWidth><TileHeight>256</TileHeight>
<MatrixWidth>2</MatrixWidth><MatrixHeight>1</MatrixHeight></TileMatrix>
</TileMatrixSet></Contents></Capabilities>`;

const GEOPLATEFORME = 'services/wmts-capabilities.xml';
const wmtsCases = [
  { capabilities: GEOPLATEFORME, layer: 'GEOGRAPHICALGRIDSYSTEMS.PLANIGNV2.L93' },
  { capabilities: GEOPLATEFORME, layer: 'ORTHOIMAGERY.ORTHOPHOTOS.LOW_RES.CRS84', matrixSet: 'WGS84G_PO_0_12' },
  { xml: EPSG_4326, layer: 'a' },
  { capabilities: GEOPLATEFORME, layer: 'NOPE' },
  { capabilities: GEOPLATEFORME, layer: 'GEOGRAPHICALGRIDSYSTEMS.PLANIGNV2.L93', matrixSet: 'PM' },
];
const wmts = [];

for (const c of wmtsCases) {
  const xml = c.capabilities ? read(c.capabilities) : (c.xml ?? '');

  wmts.push({
    ...c,
    ...(await outcome(() => parseWmtsGrid(xml, c.layer, c.matrixSet ? { matrixSet: c.matrixSet } : {}))),
  });
}

const WORLD_CRS84 = 'tile-matrix-sets/WorldCRS84Quad.json';
const worldCrs84 = JSON.parse(read(WORLD_CRS84)) as { tileMatrices: { pointOfOrigin: number[] }[] };
/** A tile matrix set changed from an official one: its `changes` over its members, its matrices' `matrix` over each */
const ogcCases: { file: string; changes?: object; matrix?: object; limits?: object[] }[] = [
  { file: 'tile-matrix-sets/WebMercatorQuad.json' },
  {
    file: WORLD_CRS84,
    limits: [
      { tileMatrix: '1', minTileCol: 0, minTileRow: 0, maxTileCol: 3, maxTileRow: 1 },
      { tileMatrix: '2', minTileCol: 4, minTileRow: 1, maxTileCol: 5, maxTileRow: 2 },
    ],
  },
  // Northing first (its ordered axes Y, X)
  { file: 'tile-matrix-sets/EuropeanETRS89_LAEAQuad.json' },
  // EPSG:4326 without its axes listed: latitude first
  {
    file: WORLD_CRS84,
    changes: { crs: 'http://www.opengis.net/def/crs/EPSG/0/4326', orderedAxes: undefined },
    matrix: { pointOfOrigin: [90, -180] },
  },
  // A CRS object naming its URI, matrices without sizes (256 pixels, unbounded)
  {
    file: WORLD_CRS84,
    changes: { crs: { uri: 'http://www.opengis.net/def/crs/OGC/1.3/CRS84' } },
    matrix: { tileWidth: undefined, tileHeight: undefined, matrixWidth: undefined, matrixHeight: undefined },
  },
  { file: WORLD_CRS84, matrix: { cornerOfOrigin: 'bottomLeft' } },
  { file: WORLD_CRS84, matrix: { variableMatrixWidths: [{ coalesce: 2, minTileRow: 0, maxTileRow: 0 }] } },
  { file: WORLD_CRS84, changes: { crs: undefined } },
];
const ogc = [];

for (const c of ogcCases) {
  const tms = JSON.parse(read(c.file)) as typeof worldCrs84;
  const changed = {
    ...tms,
    ...c.changes,
    tileMatrices: tms.tileMatrices.slice(0, 3).map((m) => ({ ...m, ...c.matrix })),
  };
  // The official ones whole, the changed ones by their first three matrices
  const json = JSON.stringify(c.changes || c.matrix ? changed : tms);

  // A tileset's limits applied as `ogcTiles` applies them
  const limited = async () => {
    const set = await parseTileMatrixSet(json);
    const limits = new Map((c.limits ?? []).map((l) => [String((l as { tileMatrix: string }).tileMatrix), l]));

    if (limits.size === 0) return set;

    return {
      ...set,
      matrices: set.matrices.flatMap((m: { id: string }) => {
        const l = limits.get(m.id) as Record<string, number> | undefined;

        return l ? [{ ...m, limits: [l.minTileCol, l.minTileRow, l.maxTileCol, l.maxTileRow] }] : [];
      }),
    };
  };

  const result = await outcome(limited);
  const whole = Object.keys(sets[c.file.replace(/^.*\/|\.json$/g, '')]?.matrices ?? {});

  if (
    json === JSON.stringify(tms) &&
    !c.limits &&
    isGrid(result.expected) &&
    result.expected.matrices.length !== whole.length
  )
    throw new Error(`${c.file}: ${result.expected.matrices.length} matrices read, ${whole.length} in the reference`);
  ogc.push({ ...c, json, ...result });
}

/** OGC API - Tiles answers: a vector tileset in Web Mercator listed with another, a map tileset, a map tileset in
 * WorldCRS84Quad linking its tile matrix set, a tileset in another grid without that link */
const BASE = 'https://example.org/collections/c';
const vector = {
  dataType: 'vector',
  tileMatrixSetURI: 'http://www.opengis.net/def/tilematrixset/OGC/1.0/WebMercatorQuad',
  tileMatrixSetLimits: [{ tileMatrix: '5' }, { tileMatrix: '16' }],
  attribution: '© example',
  links: [
    {
      rel: 'item',
      type: 'application/vnd.mapbox-vector-tile',
      href: 'WebMercatorQuad/{tileMatrix}/{tileRow}/{tileCol}?f=mvt',
      templated: true,
    },
  ],
};
const list = (ids: string[]) => ({
  tilesets: ids.map((id) => ({
    tileMatrixSetURI: `http://www.opengis.net/def/tilematrixset/OGC/1.0/${id}`,
    links: [{ rel: 'self', href: `tiles/${id}` }],
  })),
});
const map = (id: string) => ({
  dataType: 'map',
  tileMatrixSetURI: `http://www.opengis.net/def/tilematrixset/OGC/1.0/${id}`,
  tileMatrixSetLimits: [{ tileMatrix: '1', minTileCol: 0, minTileRow: 0, maxTileCol: 3, maxTileRow: 1 }],
  links: [
    { rel: 'http://www.opengis.net/def/rel/ogc/1.0/tiling-scheme', href: `/tileMatrixSets/${id}` },
    { rel: 'item', type: 'image/png', href: `${id}/{tileMatrix}/{tileRow}/{tileCol}.png` },
  ],
});
const tilesetCases: { url: string; answers: Record<string, unknown>; tileMatrixSet?: string; mapTiles?: boolean }[] = [
  {
    url: `${BASE}/tiles`,
    answers: {
      [`${BASE}/tiles`]: list(['WorldCRS84Quad', 'WebMercatorQuad']),
      [`${BASE}/tiles/WebMercatorQuad`]: vector,
    },
  },
  {
    url: `${BASE}/tiles`,
    answers: { [`${BASE}/tiles`]: list(['WebMercatorQuad']), [`${BASE}/tiles/WebMercatorQuad`]: vector },
    mapTiles: true,
  },
  ...[false, true].map((mapTiles) => ({
    url: `${BASE}/map/tiles/WebMercatorQuad`,
    answers: {
      [`${BASE}/map/tiles/WebMercatorQuad`]: {
        dataType: 'map',
        tileMatrixSetId: 'WebMercatorQuad',
        links: [
          { rel: 'item', type: 'image/png', href: 'https://tiles.example.org/{tileMatrix}/{tileRow}/{tileCol}.png' },
        ],
      },
    },
    mapTiles,
  })),
  ...[undefined, 'EuropeanETRS89_LAEAQuad'].flatMap((tileMatrixSet) =>
    [false, true].map((mapTiles) => ({
      url: `${BASE}/map/tiles`,
      answers: {
        [`${BASE}/map/tiles`]: list(['WorldCRS84Quad', 'EuropeanETRS89_LAEAQuad']),
        [`${BASE}/map/tiles/WorldCRS84Quad`]: map('WorldCRS84Quad'),
        [`${BASE}/map/tiles/EuropeanETRS89_LAEAQuad`]: map('EuropeanETRS89_LAEAQuad'),
        'https://example.org/tileMatrixSets/WorldCRS84Quad': JSON.parse(read(WORLD_CRS84)),
        'https://example.org/tileMatrixSets/EuropeanETRS89_LAEAQuad': JSON.parse(
          read('tile-matrix-sets/EuropeanETRS89_LAEAQuad.json'),
        ),
      },
      mapTiles,
      ...(tileMatrixSet ? { tileMatrixSet } : {}),
    })),
  ),
  {
    url: `${BASE}/t`,
    answers: {
      [`${BASE}/t`]: {
        tileMatrixSetId: 'WorldCRS84Quad',
        links: [{ rel: 'item', href: '{tileMatrix}/{tileRow}/{tileCol}' }],
      },
    },
  },
  { url: `${BASE}/u`, answers: { [`${BASE}/u`]: { links: [] } } },
];
const tilesets = [];
const original = globalThis.fetch;

for (const c of tilesetCases) {
  globalThis.fetch = (async (input: URL | string) => {
    const answer = c.answers[String(input)];

    return answer === undefined ? new Response('', { status: 404 }) : Response.json(answer);
  }) as unknown as typeof fetch;

  const options = c.tileMatrixSet ? { tileMatrixSet: c.tileMatrixSet } : {};

  tilesets.push({
    ...c,
    ...(await outcome(() => (c.mapTiles ? ogcMapTiles(c.url, options) : ogcTiles(c.url, options)))),
  });
}
globalThis.fetch = original;

writeFileSync(
  join(root, 'tests/fixtures/tile-matrix-sets.json'),
  `${JSON.stringify(
    {
      $comment:
        'Made by scripts/test/tile-matrix-sets-fixture.ts, do not edit. Numbers equal within `tolerance` (relative: the scale denominators are written with 13 to 16 digits); an error matches by its message containing `error`.',
      tolerance: 1e-9,
      wmts,
      ogc,
      tilesets,
    },
    null,
    2,
  )}\n`,
);
// In the repository's format (biome's), as the lint checks it
Bun.spawnSync(['bunx', 'biome', 'format', '--write', join(root, 'tests/fixtures/tile-matrix-sets.json')]);
console.log(`${wmts.length} WMTS, ${ogc.length} OGC JSON, ${tilesets.length} tilesets`);
