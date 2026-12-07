import { describe, expect, test } from 'bun:test';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { type FeatureCollection, featuresOf, polygonGeometry, sourceOf } from '../../src/data/features.ts';
import { reproject } from '../../src/data/reproject.ts';
import {
  type ApplicationCrs,
  Crs,
  epsgCode,
  forwardMany,
  getCrs,
  gridNorth,
  isComputedCrs,
  isGeographic,
  readProj4,
  registerCrs,
} from '../../src/geodesy/geodesy.api.ts';
import { crsDefinitionsAfter } from '../../src/geodesy/module.ts';
import { bytesOfBase64 } from '../../src/util/base64.ts';
import { RAD } from '../../src/util/geo.ts';
import { isRecord } from '../../src/util/guards.ts';
import embedded from '../../src/wasm/isard_geodesy_wasm.js';

/** A reference point of `tests/fixtures/crs.json`: EPSG code, longitude, latitude (degrees), easting, northing (metres),
 * the meridians' convergence (degrees), from PROJ (`cargo run -p isard-tools -- proj-check --write`) */
interface Reference {
  code: number;
  lon: number;
  lat: number;
  x: number;
  y: number;
  convergence: number;
}

const isReference = (value: unknown): value is Reference =>
  isRecord(value) && ['code', 'lon', 'lat', 'x', 'y', 'convergence'].every((key) => typeof value[key] === 'number');

/** The same points as the Rust tests of the projections read (`crates/domain/geodesy/tests/proj.rs`) */
const fixture: unknown = JSON.parse(readFileSync(join(import.meta.dir, '../../../../tests/fixtures/crs.json'), 'utf8'));
const points = isRecord(fixture) && Array.isArray(fixture.points) ? fixture.points : [];
const REFERENCES = points.filter(isReference);

/** Metres of the ground between two longitudes and latitudes (degrees), on the sphere of radius a: near enough for a
 * millimetre */
const ground = ([lon, lat]: readonly number[], [lon2, lat2]: readonly number[]) =>
  6378137 * RAD * Math.hypot(((lon ?? 0) - (lon2 ?? 0)) * Math.cos((lat2 ?? 0) * RAD), (lat ?? 0) - (lat2 ?? 0));

/** The meridians' convergence of a CRS at a point (degrees): the grid's north to the meridian's, clockwise, read
 * from the projection itself (a central difference along the meridian) */
const convergence = (crs: Crs | ApplicationCrs, lon: number, lat: number) => {
  const h = 1e-5;
  const [x1 = 0, y1 = 0] = crs.forward([lon, lat - h]);
  const [x2 = 0, y2 = 0] = crs.forward([lon, lat + h]);

  return Math.atan2(x1 - x2, y2 - y1) / RAD;
};

describe('built-in CRSs', () => {
  test('the reference points are read', () => {
    expect(REFERENCES).toHaveLength(points.length);
    expect(REFERENCES.length).toBeGreaterThan(70);
  });

  test.each(REFERENCES)('EPSG:$code at $lon, $lat: within a millimetre of PROJ, both ways', (r) => {
    const crs = getCrs(`EPSG:${r.code}`);
    const [x = 0, y = 0] = crs.forward([r.lon, r.lat]);

    expect(Math.hypot(x - r.x, y - r.y)).toBeLessThan(1e-3);
    expect(ground(crs.inverse([r.x, r.y]), [r.lon, r.lat])).toBeLessThan(1e-3);

    // Within 1e-6 degree, the angles brought into ±180°
    const turn = convergence(crs, r.lon, r.lat) - r.convergence;

    expect(Math.abs(turn - 360 * Math.round(turn / 360))).toBeLessThan(1e-6);
  });

  test('round trips across France and a UTM zone, to the micrometre', () => {
    const l93 = getCrs('EPSG:2154');
    const utm = getCrs('EPSG:32632');
    const lons = Array.from({ length: 11 }, (_, k) => -5 + 1.5 * k);
    const lats = Array.from({ length: 11 }, (_, k) => 41 + k);

    lons.forEach((lon) => {
      lats.forEach((lat) => {
        const [x = 0, y = 0] = l93.forward([lon, lat]);
        const [a = 0, b = 0] = l93.inverse([x, y]);

        expect(Math.hypot(a - lon, b - lat)).toBeLessThan(1e-11);

        const [u = 0, v = 0] = utm.forward([lon + 4, lat]);
        const [c = 0, d = 0] = utm.inverse([u, v]);

        expect(Math.hypot(c - lon - 4, d - lat)).toBeLessThan(1e-11);
      });
    });
  });

  test('Web Mercator in metres, longitudes and latitudes as they are', () => {
    const [x = 0, y = 0] = getCrs('EPSG:3857').forward([180, 0]);

    expect(x).toBeCloseTo(20037508.342789244, 6);
    expect(y).toBeCloseTo(0, 6);

    const [lon = 0, lat = 0] = getCrs('EPSG:3857').inverse([0, 20037508.342789244]);

    expect(lon).toBe(0);
    expect(lat).toBeCloseTo(85.0511287798, 9);
    expect(getCrs('EPSG:4326').forward([2.5, 48])).toEqual([2.5, 48]);
  });

  test('names: EPSG, URN, URL, CRS84, the IGN, the old names of Web Mercator', () => {
    expect(epsgCode('EPSG:2154')).toBe(2154);
    expect(epsgCode('urn:ogc:def:crs:EPSG::2154')).toBe(2154);
    expect(epsgCode('urn:ogc:def:crs:EPSG:6.3:3946')).toBe(3946);
    expect(epsgCode('http://www.opengis.net/def/crs/EPSG/0/32631')).toBe(32631);
    expect(epsgCode('urn:ogc:def:crs:OGC:1.3:CRS84')).toBe(4326);
    expect(epsgCode('CRS:84')).toBe(4326);
    expect(epsgCode('IGNF:LAMB93')).toBe(2154);
    expect(epsgCode('EPSG:900913')).toBe(3857);
    expect(epsgCode('LAMB93')).toBeUndefined();
    expect(isGeographic('EPSG:4326') && isGeographic('EPSG:4171') && !isGeographic('EPSG:2154')).toBe(true);
    expect(getCrs('urn:ogc:def:crs:EPSG::2154').forward([2.35, 48.85])).toEqual(
      getCrs('EPSG:2154').forward([2.35, 48.85]),
    );
    // A name asked again is the same object, without a call to the module
    expect(getCrs('EPSG:2154')).toBe(getCrs('EPSG:2154'));
  });

  test('an unknown CRS throws, naming the way to register it', () => {
    expect(() => getCrs('EPSG:27572')).toThrow("registerCrs('EPSG:27572', proj4('EPSG:27572'))");
    expect(() => getCrs('EPSG:3035')).toThrow();
  });
});

describe('plugged CRSs', () => {
  /** A stand-in for a proj4 converter (`proj4('EPSG:…')`): metres east and north of 0° on a sphere */
  const plate: ApplicationCrs = {
    forward: ([lon, lat]) => [lon * 100000, lat * 100000],
    inverse: ([x, y]) => [x / 100000, y / 100000],
  };

  test('an object with forward and inverse is a CRS; registered, its name too', () => {
    expect(getCrs(plate)).toBe(plate);
    registerCrs('EPSG:99999', plate);
    expect(getCrs('urn:ogc:def:crs:EPSG::99999')).toBe(plate);
    registerCrs('local:plate', plate);
    expect(getCrs('LOCAL:PLATE')).toBe(plate);
    // A point at a time through its own conversions; its grid north from them (north up: 0)
    const points = new Float64Array([1, 2, 3, 4]);

    forwardMany('local:plate', points);
    expect([...points]).toEqual([100000, 200000, 300000, 400000]);
    expect(gridNorth(plate, [1, 2])).toBeCloseTo(0, 9);
  });

  test('a proj4 definition is read by isard, a Crs of its own, and its parameters kept for the workers', () => {
    const lambert93 =
      '+proj=lcc +lat_0=46.5 +lon_0=3 +lat_1=49 +lat_2=44 +x_0=700000 +y_0=6600000 +ellps=GRS80 +towgs84=0,0,0,0,0,0,0 +units=m +no_defs';

    registerCrs('test:lambert93', lambert93);

    const crs = getCrs('TEST:LAMBERT93');
    const [x = 0, y = 0] = crs.forward([2.35, 48.85]);
    const [bx = 0, by = 0] = getCrs('EPSG:2154').forward([2.35, 48.85]);

    expect(crs).toBeInstanceOf(Crs);
    expect(Math.hypot(x - bx, y - by)).toBeLessThan(1e-6);
    expect(isComputedCrs('test:lambert93') && !isComputedCrs('local:plate')).toBe(true);
    // The workers are sent its parameters, read by the texts module, never its text
    const sent = crsDefinitionsAfter(0);

    expect(sent?.names.at(-1)).toBe('test:lambert93');
    expect([...(sent?.parameters.slice(-9) ?? [])]).toEqual([...readProj4('test:lambert93', lambert93)]);
    expect(() => registerCrs('test:feet', '+proj=lcc +lat_1=49 +lat_2=44 +units=us-ft')).toThrow('test:feet');
  });
});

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

describe('grid north', () => {
  test("none on Lambert-93's central meridian, its convergence n × (λ - 3°) elsewhere", () => {
    expect(gridNorth('EPSG:2154', [3, 46.5])).toBeCloseTo(0, 6);
    // n = sin of the cone's parallel, some 0.7256
    expect(Math.abs(gridNorth('EPSG:2154', [-4.49, 48.39]))).toBeCloseTo(0.7256 * 7.49, 1);
    expect(Math.sign(gridNorth('EPSG:2154', [7.75, 48.58]))).toBe(-Math.sign(gridNorth('EPSG:2154', [-4.49, 48.39])));
  });

  test("PROJ's meridians' convergence on the reference points (tests/fixtures/crs.json)", () => {
    expect(REFERENCES.length).toBeGreaterThan(70);
    REFERENCES.forEach((p) => {
      const turn = gridNorth(`EPSG:${p.code}`, [p.lon, p.lat]) - p.convergence;

      // Within 1e-6°, as the Rust projections and the command line
      expect(Math.abs(turn - 360 * Math.round(turn / 360))).toBeLessThan(1e-6);
    });
  });
});

/** What the hand-written registry did with CRS names (`tests/fixtures/crs-names.json`, a characterization), replayed
 * on the registry of `bindings/geodesy`, a module instance apart: its registrations hide built-in CRSs, which the
 * other test files run in this process need */
interface NameState {
  name: string;
  code: number | null;
  known: boolean;
  builtIn: boolean;
  geographic: boolean;
  areaOfUse: number[] | null;
}

describe('CRS names as tests/fixtures/crs-names.json recorded them', async () => {
  const names = JSON.parse(
    readFileSync(join(import.meta.dir, '../../../../tests/fixtures/crs-names.json'), 'utf8'),
  ) as {
    names: NameState[];
    unknown: { name: string; message: string }[];
    registered: (NameState & { register: string; found: boolean })[];
  };
  // The query makes Bun load wasm-bindgen's glue again, instantiated on a memory of its own: its registry empty
  const apart = '../../src/wasm/isard_geodesy.js?names';
  const glue = (await import(apart)) as typeof import('../../src/wasm/isard_geodesy.js');

  glue.initSync({ module: new WebAssembly.Module(bytesOfBase64(embedded ?? '')) });

  const { getCrs, isBuiltInCrs, isGeographic, isKnownCrs, registerCrs } = glue;
  const areaOfUse = (name: string) => {
    const area = glue.areaOfUse(name);

    return area && [...area];
  };
  const stateOf = (name: string): NameState => ({
    name,
    code: epsgCode(name) ?? null,
    known: isKnownCrs(name),
    builtIn: isBuiltInCrs(name),
    geographic: isGeographic(name),
    areaOfUse: areaOfUse(name) ?? null,
  });

  test('each name read, known, built in, geographic and its area of use as recorded', () => {
    for (const recorded of names.names) expect(stateOf(recorded.name)).toEqual(recorded);
  });

  test('an unknown name throws the recorded message', () => {
    for (const { name, message } of names.unknown) expect(() => getCrs(name)).toThrow(message);
  });

  test("an application's CRS registered under a name is found by its other forms, over a built-in one", () => {
    for (const { register, found, ...recorded } of names.registered) {
      const crs: ApplicationCrs = { forward: ([x, y]) => [x, y], inverse: ([x, y]) => [x, y] };

      registerCrs(register, crs);
      expect([register, getCrs(recorded.name) === crs]).toEqual([register, found]);
      expect(stateOf(recorded.name)).toEqual(recorded);
    }
  });
});
