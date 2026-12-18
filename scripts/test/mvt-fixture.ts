/**
 * Writes the MVT contract test's fixture, `tests/fixtures/mvt.json`, from the reference reader: `@mapbox/vector-tile`
 * on `pbf` (MapLibre GL JS reads its tiles with them). Never edited by hand: run this again when a tile or a case
 * changes.
 *
 *   bun scripts/test/mvt-fixture.ts
 *
 * Its cases, each read by the TypeScript test (`packages/typescript/test/data/mvt.test.ts`) and by the Rust test
 * (`crates/domain/layers/tests/mvt.rs`):
 *
 * - `tiles`: tiles recorded by the visual tests (`tests/visual/fixtures/`, read where they are) and the LiDAR HD
 *   index (`crates/domain/layers/data/lidar/`), per layer the summary of `mvt-fingerprint.ts`;
 * - `cases`: small tiles written here, for the edges real tiles seldom have (every kind of value, a 10-byte varint,
 *   holes, several points, no geometry, no type, an empty tile);
 * - `malformed`: tiles the reference reads wrongly or not at all. They are isard's rule, not the reference's: an error
 *   for the whole tile, never a panic or a tile read in part.
 */

import { readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { gunzipSync } from 'node:zlib';
import { VectorTile } from '@mapbox/vector-tile';
import { $ } from 'bun';
import { PbfReader } from 'pbf';
import { type ReadFeature, summary } from '../../packages/typescript/test/data/mvt-fingerprint.ts';
import {
  bytes,
  command,
  double,
  string,
  tag,
  uint,
  varint,
  zigzag,
} from '../../packages/typescript/test/data/mvt-writer.ts';

const root = join(import.meta.dir, '../..');
const version = (name: string) =>
  (JSON.parse(readFileSync(join(root, 'node_modules', name, 'package.json'), 'utf8')) as { version: string }).version;

/** The recorded tiles: what each is, its file in the repository (a visual test's recording is the body gzipped) and
 * where it was served */
const TILES = [
  [
    'Paris z14, OpenFreeMap',
    'tests/visual/fixtures/b2d19b54710781f19f62.gz',
    'https://tiles.openfreemap.org/planet/20261011_080001_pt/14/8298/5636.pbf',
  ],
  [
    'Paris z14, PLAN IGN',
    'tests/visual/fixtures/89b67950a7878321de96.gz',
    'https://data.geopf.fr/tms/1.0.0/PLAN.IGN/14/8298/5636.pbf',
  ],
  [
    'the Alps z12, OpenFreeMap',
    'tests/visual/fixtures/e6f9d25cca85d76cdef3.gz',
    'https://tiles.openfreemap.org/planet/20261011_080001_pt/12/2123/1474.pbf',
  ],
  [
    'the world z1, OpenFreeMap',
    'tests/visual/fixtures/1bd82b99cb537302d8b6.gz',
    'https://tiles.openfreemap.org/planet/20261011_080001_pt/1/0/0.pbf',
  ],
  [
    'countryside z14, OpenFreeMap',
    'tests/visual/fixtures/061d47c20ed88a75358c.gz',
    'https://tiles.openfreemap.org/planet/20261011_080001_pt/14/8320/5945.pbf',
  ],
  [
    'North Rhine-Westphalia z11, an OGC API',
    'tests/visual/fixtures/16cf6ef39dd8373a5fee.gz',
    'https://ogc-api.nrw.de/lika/v1/collections/nutzung/tiles/AdV_25832/11/1072/658?f=mvt',
  ],
  [
    "LiDAR HD's index z12, IGN",
    'crates/domain/layers/data/lidar/lidar_hd_12_2074_1409.pbf',
    'https://data.geopf.fr/tms/1.0.0/IGNF_NUAGES-DE-POINTS-LIDAR-HD-produit/12/2074/1409.pbf',
  ],
] as const;

/** A tile's bytes, ungzipped if its file is */
const tileBytes = (file: string): Uint8Array => {
  const raw = readFileSync(join(root, file));

  return new Uint8Array(file.endsWith('.gz') ? gunzipSync(raw) : raw);
};

/** A layer of `name` holding `features`, its `keys` and `values` (already encoded) */
const layer = (name: string, features: number[][], keys: string[] = [], values: number[][] = [], extent?: number) => [
  ...string(1, name),
  ...features.flatMap((f) => bytes(2, f)),
  ...keys.flatMap((k) => string(3, k)),
  ...values.flatMap((v) => bytes(4, v)),
  ...(extent === undefined ? [] : uint(5, extent)),
];
const tileOf = (...layers: number[][]) => Uint8Array.from(layers.flatMap((l) => bytes(3, l)));
/** A point list's commands: a `MoveTo` to the first point, a `LineTo` through the others, from the cursor (0, 0) */
const path = (points: [number, number][], close = false, from: [number, number] = [0, 0]) => {
  let [x, y] = from;
  const out: number[] = [];

  points.forEach(([px, py], i) => {
    if (i === 0) out.push(...command(1, 1));
    else if (i === 1) out.push(...command(2, points.length - 1));
    out.push(...varint(zigzag(px - x)), ...varint(zigzag(py - y)));
    [x, y] = [px, py];
  });

  return close ? [...out, ...command(7, 1)] : out;
};
const geometry = (commands: number[]) => bytes(4, commands);
const tags = (indices: number[]) =>
  bytes(
    2,
    indices.flatMap((i) => varint(i)),
  );

/** Small tiles for the edges, with what they test */
const CASES: [string, Uint8Array][] = [
  [
    'values: a string (characters of 2, 3 and 4 bytes), a float, a double, a negative int64, a large one, a sint64, a uint64, booleans',
    tileOf(
      layer(
        'places',
        [
          [
            ...tags([0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8]),
            ...uint(3, 1),
            ...geometry(path([[10, 20]])),
          ],
        ],
        ['name', 'f', 'd', 'neg', 'big', 'sint', 'uint', 'yes', 'no'],
        [
          string(1, 'Paris – Île-de-France 🗼'),
          [...tag(2, 5), ...new Uint8Array(Float32Array.of(0.1).buffer)],
          double(3, 1.5),
          uint(4, -1n),
          uint(4, -123456789n),
          uint(6, zigzag(-42)),
          uint(5, 2 ** 40),
          uint(7, 1),
          uint(7, 0),
        ],
        512,
      ),
    ),
  ],
  [
    'a 10-byte varint in an unknown field keeps the next fields in step',
    tileOf([
      ...uint(9, -5n),
      ...layer('roads', [
        [
          ...uint(3, 2),
          ...geometry(
            path([
              [0, 0],
              [5, 5],
            ]),
          ),
        ],
      ]),
    ]),
  ],
  [
    'a polygon with a hole, each ring closed by ClosePath, the cursor carried from one ring to the next',
    tileOf(
      layer('water', [
        [
          ...uint(3, 3),
          ...geometry([
            ...path(
              [
                [0, 0],
                [10, 0],
                [10, 10],
              ],
              true,
            ),
            ...path(
              [
                [5, 7],
                [6, 6],
              ],
              true,
              [10, 10],
            ),
          ]),
        ],
      ]),
    ),
  ],
  [
    'several points in one MoveTo, a line, an id, the same key twice (the last one kept)',
    tileOf(
      layer(
        'poi',
        [
          [
            ...uint(1, 42),
            ...tags([0, 0, 0, 1]),
            ...uint(3, 1),
            ...geometry([...command(1, 3), ...[1, 2, 3, 4, 5, 6].flatMap((v) => varint(zigzag(v)))]),
          ],
          [
            ...uint(1, 7),
            ...uint(3, 2),
            ...geometry(
              path([
                [1, 1],
                [2, 3],
                [5, 8],
              ]),
            ),
          ],
        ],
        ['class'],
        [string(1, 'first'), string(1, 'second')],
      ),
    ),
  ],
  [
    'a feature without geometry, one without type, a LineTo before any MoveTo (left out)',
    tileOf(
      layer('odd', [
        [...uint(3, 3)],
        [...geometry(path([[3, 3]]))],
        [
          ...uint(3, 2),
          ...geometry([
            ...command(2, 1),
            ...varint(zigzag(1)),
            ...varint(zigzag(1)),
            ...path(
              [
                [4, 4],
                [5, 5],
              ],
              false,
              [1, 1],
            ),
          ]),
        ],
      ]),
    ),
  ],
  ['an empty tile', new Uint8Array(0)],
];

/** Tiles the reference does not read right: isard reads none of them (an error) */
const MALFORMED: [string, Uint8Array][] = [
  [
    "a property past its layer's keys",
    tileOf(layer('l', [[...tags([3, 0]), ...uint(3, 1), ...geometry(path([[1, 1]]))]], ['k'], [string(1, 'v')])),
  ],
  [
    'a key without its value',
    tileOf(layer('l', [[...tags([0]), ...uint(3, 1), ...geometry(path([[1, 1]]))]], ['k'], [string(1, 'v')])),
  ],
  [
    'a LineTo of a million points with one coordinate',
    tileOf(layer('lines', [[...uint(3, 2), ...geometry([...command(2, 1_000_000), ...varint(zigzag(1))])]])),
  ],
  ['a geometry command 4', tileOf(layer('l', [[...uint(3, 1), ...geometry([...command(4, 1), 0, 0])]]))],
  ['a length far past the end', Uint8Array.from([...tag(3, 2), ...varint(2 ** 40), 1, 2])],
  [
    'a tile cut in the middle of a feature',
    tileOf(
      layer('lines', [
        [
          ...uint(3, 2),
          ...geometry(
            path([
              [0, 0],
              [100, 100],
              [200, 50],
            ]),
          ),
        ],
      ]),
    ).subarray(0, 14),
  ],
];

/** The layers of a tile as the reference reads them */
const reference = (data: Uint8Array) =>
  Object.values(new VectorTile(new PbfReader(data)).layers).map((l) => {
    const features: ReadFeature[] = Array.from({ length: l.length }, (_, i) => {
      const f = l.feature(i);
      // A feature without geometry: the reference throws on reading it
      const lists = (f as unknown as { _geometry: number })._geometry < 0 ? [] : f.loadGeometry();

      return {
        type: f.type,
        ...(f.id === undefined ? {} : { id: f.id }),
        properties: f.properties as Record<string, string | number | boolean>,
        geometry: lists.map((list) => list.flatMap((p) => [p.x, p.y])),
      };
    });

    return summary(l.name, l.extent, features);
  });

const fixture = {
  $comment:
    'Made by `bun scripts/test/mvt-fixture.ts` from the reference reader; never edited by hand. What each summary holds: packages/typescript/test/data/mvt-fingerprint.ts',
  reference: `@mapbox/vector-tile ${version('@mapbox/vector-tile')} on pbf ${version('pbf')}`,
  tolerance: {
    relative: 1e-15,
    $comment:
      'The numbers of the first features, as JSON writes them, read back within a part in 10^15 (a reader of decimal numbers may miss the last bit); every count, coordinate and fingerprint exactly',
  },
  tiles: TILES.map(([name, file, url]) => ({ name, file, url, layers: reference(tileBytes(file)) })),
  cases: CASES.map(([name, data]) => ({ name, bytes: [...data], layers: reference(data) })),
  malformed: MALFORMED.map(([name, data]) => ({ name, bytes: [...data] })),
};

const out = join(root, 'tests/fixtures/mvt.json');

writeFileSync(out, `${JSON.stringify(fixture, null, 2)}\n`);
// In the repository's format, so that writing it again changes nothing
await $`${join(root, 'node_modules/.bin/biome')} format --write ${out}`.quiet();
console.log(
  `tests/fixtures/mvt.json: ${fixture.tiles.length} tiles, ${fixture.cases.length} cases, ${fixture.malformed.length} malformed tiles (${fixture.reference})`,
);
