import { describe, expect, test } from 'bun:test';
import { type FeatureCollection, featuresOf, polygonGeometry, sourceOf } from '../../src/data/features.ts';
import { reproject } from '../../src/data/reproject.ts';
import { getCrs } from '../../src/generated/geodesy/geodesy.ts';

describe('reproject', () => {
  const collection = (name?: string): FeatureCollection => ({
    type: 'FeatureCollection',
    ...(name ? { crs: { type: 'name', properties: { name } } } : {}),
    features: [
      {
        type: 'Feature',
        properties: { a: 1 },
        geometry: { type: 'Point', coordinates: [652011.8817, 6860882.5655, 35] },
      },
      {
        type: 'Feature',
        properties: { b: 2 },
        geometry: {
          type: 'GeometryCollection',
          geometries: [
            {
              type: 'LineString',
              coordinates: [
                [700000, 6600000],
                [652011.8817, 6860882.5655],
              ],
            },
            {
              type: 'MultiPolygon',
              coordinates: [
                [
                  [
                    [700000, 6600000],
                    [700100, 6600000],
                    [700000, 6600100],
                    [700000, 6600000],
                  ],
                ],
              ],
            },
          ],
        },
      },
    ],
  });

  test('from the CRS its crs member names, altitudes and properties kept', () => {
    const data = collection('urn:ogc:def:crs:EPSG::2154');
    const out = reproject(data);

    expect(out.crs).toBeUndefined();

    const point = out.features[0]?.geometry as { coordinates: number[] };

    expect(point.coordinates[0]).toBeCloseTo(2.3461, 9);
    expect(point.coordinates[1]).toBeCloseTo(48.8462, 9);
    expect(point.coordinates[2]).toBe(35);
    expect(out.features[1]?.properties).toBe(data.features[1]?.properties as Record<string, unknown>);

    const both = out.features[1]?.geometry as { geometries: { coordinates: number[][] }[] } | undefined;
    const line = both?.geometries[0];

    expect(line?.coordinates[0]?.[0]).toBeCloseTo(3, 12);
    expect(line?.coordinates[0]?.[1]).toBeCloseTo(46.5, 12);
    // The input untouched
    expect((data.features[0]?.geometry as { coordinates: number[] } | undefined)?.coordinates[0]).toBe(652011.8817);
  });

  test('from a CRS given; nothing to do in longitudes and latitudes or without a CRS', () => {
    const out = reproject(collection().features, 'EPSG:2154');

    expect((out.features[0]?.geometry as { coordinates: number[] } | undefined)?.coordinates[1]).toBeCloseTo(
      48.8462,
      9,
    );

    const wgs84 = collection('urn:ogc:def:crs:OGC:1.3:CRS84');

    expect(reproject(wgs84).features).toBe(wgs84.features);
    expect(reproject(collection()).features[0]?.geometry).toEqual(collection().features[0]?.geometry ?? null);
  });

  test('the feature layers reproject a collection naming its CRS, once', () => {
    const data = collection('EPSG:2154');
    const features = featuresOf(data);

    expect((features[0]?.geometry as { coordinates: number[] } | undefined)?.coordinates[0]).toBeCloseTo(2.3461, 9);
    expect(featuresOf(data)).toBe(features);

    const plain = collection();

    expect(featuresOf(plain)).toBe(plain.features);
  });

  test('the feature layers read the positions as given, made Mercator in one call: no reprojected copy', () => {
    const data = collection('EPSG:2154');
    const { features, crs } = sourceOf(data);

    expect(features).toBe(data.features);
    expect(crs).toBe(getCrs('EPSG:2154'));
    // The same Mercator points as from the longitudes and latitudes
    const direct = polygonGeometry(features, crs).points;
    const copied = polygonGeometry(reproject(data).features).points;

    expect(direct.length).toBe(copied.length);
    direct.forEach((v, i) => {
      expect(v).toBeCloseTo(copied[i] ?? Number.NaN, 14);
    });
    expect(sourceOf(collection()).crs).toBeUndefined();
    expect(sourceOf(collection('CRS:84')).crs).toBeUndefined();
  });
});
