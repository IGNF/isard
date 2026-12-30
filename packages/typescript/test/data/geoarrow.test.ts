import { describe, expect, test } from 'bun:test';
import { makeVector, Utf8, vectorFromArray } from 'apache-arrow';
import { type GeometryColumns, type GeometryKind, geoJsonGeometry } from '../../src/data/columns.ts';
import { geoArrowColumns, isGeoArrowTable } from '../../src/data/geoarrow.ts';
import { reproject } from '../../src/data/reproject.ts';
import { getCrs } from '../../src/generated/geodesy/geodesy.ts';
import type { Feature, Geometry, Position } from '../../src/util/geojson.ts';
import { geoArrowTable, type NativeEncoding, tableOf, wkb, wkbColumn } from './geoarrow-tables.ts';

const square = (x: number, y: number, size = 1): Position[] => [
  [x, y],
  [x + size, y],
  [x + size, y + size],
  [x, y + size],
  [x, y],
];
const ROWS: Record<NativeEncoding, unknown[]> = {
  point: [
    [2.35, 48.85],
    [-1, 47.2],
  ],
  multipoint: [
    [
      [2.35, 48.85],
      [3, 45],
    ],
    [],
    [[-1, 47.2]],
  ],
  linestring: [
    [
      [0, 45],
      [1, 46],
      [2, 45],
    ],
    [
      [5, 43],
      [6, 44],
    ],
  ],
  multilinestring: [
    [
      [
        [0, 45],
        [1, 46],
      ],
      [
        [2, 45],
        [3, 46],
      ],
    ],
    [
      [
        [5, 43],
        [6, 44],
      ],
    ],
  ],
  polygon: [[square(0, 45, 2), square(0.5, 45.5, 0.5)], [square(5, 43)]],
  multipolygon: [[[square(0, 45, 2), square(0.5, 45.5, 0.5)], [square(3, 45)]], [], [[square(5, 43)]]],
};
const GEOJSON_TYPES: Record<NativeEncoding, Geometry['type']> = {
  point: 'Point',
  multipoint: 'MultiPoint',
  linestring: 'LineString',
  multilinestring: 'MultiLineString',
  polygon: 'Polygon',
  multipolygon: 'MultiPolygon',
};
const asGeoJson = (encoding: NativeEncoding): Feature[] =>
  (ROWS[encoding] as Position[][][]).map((coordinates) => ({
    type: 'Feature',
    geometry: { type: GEOJSON_TYPES[encoding], coordinates } as Geometry,
    properties: {},
  }));
/** The kinds a layer draws each encoding as */
const KINDS: Record<NativeEncoding, ('points' | 'lines' | 'polygons')[]> = {
  point: ['points'],
  multipoint: ['points'],
  linestring: ['lines'],
  multilinestring: ['lines'],
  polygon: ['lines', 'polygons'],
  multipolygon: ['lines', 'polygons'],
};
/** The geometry the same GeoJSON gives */
const fromGeoJson = (features: readonly Feature[], kind: GeometryKind) =>
  geoJsonGeometry((i) => features[i]?.geometry ?? null, features.length, kind);
const plain = (g: GeometryColumns) => ({ ...g, positions: [...g.positions], offsets: g.offsets.map((o) => [...o]) });

describe('GeoArrow tables', () => {
  test("each native encoding, interleaved or separated, gives the columns of the same GeoJSON, in each kind it's drawn as", () => {
    (Object.keys(ROWS) as NativeEncoding[]).forEach((encoding) => {
      [false, true].forEach((separated) => {
        const table = geoArrowTable(encoding, ROWS[encoding], { separated });

        expect(isGeoArrowTable(table)).toBe(true);
        KINDS[encoding].forEach((kind) => {
          const fromJson = fromGeoJson(asGeoJson(encoding), kind);
          const fromArrow = geoArrowColumns(table, kind).geometry;

          expect(plain(fromArrow)).toEqual(plain(fromJson));
        });
      });
    });
  });

  test('the third coordinate as heights, interleaved (xyz) or separated', () => {
    const rows = [
      [
        [2.3, 48.8, 35],
        [2.4, 48.9, 40],
      ],
    ];

    [false, true].forEach((separated) => {
      const { heights, positions } = geoArrowColumns(
        geoArrowTable('linestring', rows, { dims: 3, separated }),
        'lines',
      ).geometry;

      expect([...(heights ?? [])]).toEqual([35, 40]);
      expect(positions.length).toBe(4);
    });
    expect(geoArrowColumns(geoArrowTable('linestring', rows), 'lines').geometry.heights).toBeUndefined();
  });

  test('a table of several batches, and a slice of one, read as one', () => {
    const rows = ROWS.multipolygon;
    const one = geoArrowTable('multipolygon', rows);
    const two = one.slice(0, 1).concat(one.slice(1));
    const whole = plain(geoArrowColumns(one, 'polygons').geometry);

    expect(two.batches.length).toBe(2);
    expect(plain(geoArrowColumns(two, 'polygons').geometry)).toEqual(whole);
    expect(plain(geoArrowColumns(one.slice(1), 'polygons').geometry)).toEqual(
      plain(fromGeoJson(asGeoJson('multipolygon').slice(1), 'polygons')),
    );
    expect(plain(geoArrowColumns(geoArrowTable('point', ROWS.point).slice(1), 'points').geometry)).toEqual(
      plain(fromGeoJson(asGeoJson('point').slice(1), 'points')),
    );
  });

  test('attributes: numbers, 64-bit integers, strings, dictionaries, booleans and nulls, across batches', () => {
    const table = geoArrowTable('point', [...ROWS.point, [0, 0]], {
      attributes: {
        height: makeVector(Float64Array.of(1.5, 2, 3)),
        count: makeVector(BigInt64Array.of(1n, 2n, 3n)),
        name: vectorFromArray(['a', null, 'ccc'], new Utf8()),
        kind: vectorFromArray(['x', 'y', 'x']),
        open: vectorFromArray([true, false, null]),
      },
    });
    const expected = [
      { height: 1.5, count: 1, name: 'a', kind: 'x', open: true },
      { height: 2, count: 2, name: null, kind: 'y', open: false },
      { height: 3, count: 3, name: 'ccc', kind: 'x', open: null },
    ];
    const read = (t: typeof table) => {
      const columns = geoArrowColumns(t, 'points');

      return Array.from({ length: columns.length }, (_, i) => columns.properties(i));
    };

    const { attributes } = geoArrowColumns(table, 'points');
    const types = [...attributes].map(([name, c]) => [name, c.type]);

    // Kept in their buffers, but the booleans
    expect(types).toEqual([
      ['height', 'numbers'],
      ['count', 'numbers'],
      ['name', 'strings'],
      ['kind', 'dictionary'],
      ['open', 'values'],
    ]);
    expect(read(table)).toEqual(expected);
    expect(read(table.slice(0, 2).concat(table.slice(2)))).toEqual(expected);
    expect(read(table.slice(1))).toEqual(expected.slice(1));
  });

  test('each feature as GeoJSON: a single geometry for one part, a multi for more, null for none', () => {
    const columns = geoArrowColumns(
      geoArrowTable('multipolygon', ROWS.multipolygon, { attributes: { id: makeVector(Int32Array.of(7, 8, 9)) } }),
      'polygons',
    );
    const features = [0, 1, 2].map((i) => columns.feature(i));

    expect(features.map((f) => f?.geometry?.type ?? null)).toEqual(['MultiPolygon', null, 'Polygon']);
    expect(features.map((f) => f?.properties)).toEqual([{ id: 7 }, { id: 8 }, { id: 9 }]);

    const polygon = features[2]?.geometry;

    if (polygon?.type !== 'Polygon') throw new Error('not a polygon');
    polygon.coordinates[0]?.forEach((p, i) => {
      expect(p[0]).toBeCloseTo(square(5, 43)[i]?.[0] ?? 0, 9);
      expect(p[1]).toBeCloseTo(square(5, 43)[i]?.[1] ?? 0, 9);
    });
    expect(columns.feature(3)).toBeUndefined();
  });

  test('a projected CRS (a string or PROJJSON) read into Mercator; CRS84 left as it is', () => {
    const lambert = [
      [652000, 6862000],
      [700000, 6600000],
    ];
    const fromJson = geoJsonGeometry(
      (i) => {
        const [x = 0, y = 0] = lambert[i] ?? [];
        const [lon = 0, lat = 0] = getCrs('EPSG:2154').inverse([x, y]);

        return { type: 'Point', coordinates: [lon, lat] };
      },
      2,
      'points',
    );

    [
      'EPSG:2154',
      { id: { authority: 'EPSG', code: 2154 } },
      JSON.stringify({ id: { authority: 'EPSG', code: 2154 } }),
    ].forEach((crs) => {
      expect(plain(geoArrowColumns(geoArrowTable('point', lambert, { crs }), 'points').geometry)).toEqual(
        plain(fromJson),
      );
    });
    expect(plain(geoArrowColumns(geoArrowTable('point', ROWS.point, { crs: 'OGC:CRS84' }), 'points').geometry)).toEqual(
      plain(fromGeoJson(asGeoJson('point'), 'points')),
    );
  });

  test("WKB, by its extension or a GeoParquet file's metadata, its nulls no geometry, in its CRS", () => {
    const polygon = [square(0, 45, 2), square(0.5, 45.5, 0.5)];
    const column = wkbColumn([wkb({ polygon }), null, wkb({ point: [1, 2] })]);
    const geoJson: Feature[] = [
      { type: 'Feature', geometry: { type: 'Polygon', coordinates: polygon }, properties: {} },
      { type: 'Feature', geometry: null, properties: {} },
      { type: 'Feature', geometry: { type: 'Point', coordinates: [1, 2] }, properties: {} },
    ];
    const geo = (crs: unknown) =>
      new Map([
        ['geo', JSON.stringify({ primary_column: 'geometry', columns: { geometry: { encoding: 'WKB', crs } } })],
      ]);

    ['polygons', 'points'].forEach((kind) => {
      const k = kind === 'points' ? 'points' : 'polygons';
      const expected = plain(fromGeoJson(geoJson, k));

      expect(plain(geoArrowColumns(tableOf(column, 'geoarrow.wkb'), k).geometry)).toEqual(expected);
      expect(plain(geoArrowColumns(tableOf(column, '', {}, undefined, geo(null)), k).geometry)).toEqual(expected);
    });

    const lambert = wkbColumn([wkb({ point: [652000, 6862000] })]);
    const reprojected = reproject(
      [{ type: 'Feature', geometry: { type: 'Point', coordinates: [652000, 6862000] }, properties: {} }],
      'EPSG:2154',
    );

    expect(
      plain(
        geoArrowColumns(tableOf(lambert, '', {}, undefined, geo({ id: { authority: 'EPSG', code: 2154 } })), 'points')
          .geometry,
      ),
    ).toEqual(plain(fromGeoJson(reprojected.features, 'points')));
  });

  test('a table without a geometry column, or one a layer does not draw, refused', () => {
    expect(() => geoArrowColumns(tableOf(wkbColumn([]), ''), 'points')).toThrow('no GeoArrow geometry column');
    expect(() => geoArrowColumns(geoArrowTable('point', ROWS.point), 'lines')).toThrow(
      'a geoarrow.point column is not drawn as lines',
    );
    expect(() => geoArrowColumns(tableOf(wkbColumn([]), 'geoarrow.box'), 'polygons')).toThrow('geoarrow.box');
    expect(isGeoArrowTable({ type: 'FeatureCollection', features: [] })).toBe(false);
  });
});
