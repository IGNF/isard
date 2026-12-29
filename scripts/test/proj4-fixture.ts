/**
 * Writes tests/fixtures/proj4.json, read by isard-geodesy's tests (crates/domain/geodesy/tests/proj4.rs) and the SDK's
 * (packages/typescript/test/geodesy/contracts.test.ts): proj4 definitions, whether isard must read them (`EXPECTED`
 * below), the built-in EPSG code a definition read is (none for a projection isard does not build in), and for each
 * one read where PROJ places points with it (`proj`, easting and northing), its meridians' convergence and scale
 * (`proj -V`).
 *
 * The definitions: those of tests/fixtures/crs.json (the built-in CRSs, as PROJ writes them), others as PROJ writes
 * them (`projinfo EPSG:<code> -o PROJ`), and a few as files and applications give them.
 *
 *   bun scripts/test/proj4-fixture.ts          PROJ's `projinfo` and `proj` on the PATH
 */

import { execFileSync } from 'node:child_process';
import { readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { projRelease } from './proj.ts';

const root = join(import.meta.dir, '../..');

type Point = { lon: number; lat: number };

const crs = JSON.parse(readFileSync(join(root, 'tests/fixtures/crs.json'), 'utf8')) as {
  definitions: Record<string, string>;
  points: (Point & { code: number })[];
};

/** CRSs not built in, as PROJ writes them, and a point in their area */
const OTHERS: [code: number, lon: number, lat: number][] = [
  [3812, 4.35, 50.85],
  [31370, 4.35, 50.85],
  [27700, -0.12, 51.5],
  [27572, 2.35, 48.85],
  [2056, 7.44, 46.95],
  [2263, -73.98, 40.75],
  [3035, 10.0, 52.0],
  [28992, 5.39, 52.16],
  [2100, 23.72, 37.98],
  [23031, 2.35, 48.85],
  [3857, 2.35, 48.85],
  [4326, 2.35, 48.85],
];

/** Definitions as files and applications write them (a Potree's `projection`, proj4js's `defs`) */
const WRITTEN: [what: string, definition: string, lon: number, lat: number][] = [
  ['NAD83, a null shift from WGS 84 in EPSG', '+proj=utm +zone=18 +datum=NAD83 +units=m', -73.98, 40.75],
  ['GGRS87 by its name', '+proj=tmerc +lat_0=0 +lon_0=24 +k=0.9996 +x_0=500000 +y_0=0 +datum=GGRS87', 23.72, 37.98],
  ['Lambert-93 by its code', '+init=epsg:2154', 2.35, 48.85],
  ["a Potree's UTM zone", '+proj=utm +zone=31 +datum=WGS84 +units=m +no_defs', 2.35, 48.85],
  ['a UTM zone south', '+proj=utm +zone=40 +south +ellps=WGS84 +units=m', 55.45, -20.88],
  [
    'ETRS89 / UTM 31 N as a transverse Mercator with a null shift',
    '+proj=tmerc +lat_0=0 +lon_0=3 +k=0.9996 +x_0=500000 +y_0=0 +ellps=GRS80 +towgs84=0,0,0,0,0,0,0 +units=m +no_defs',
    2.35,
    48.85,
  ],
  [
    'Lambert-93 with its ellipsoid by its axes',
    '+proj=lcc +lat_1=49 +lat_2=44 +lat_0=46.5 +lon_0=3 +x_0=700000 +y_0=6600000 +a=6378137 +rf=298.257222101 +units=m +no_defs',
    2.35,
    48.85,
  ],
  ['a conic of one parallel', '+proj=lcc +lat_1=45 +lat_0=45 +lon_0=0 +x_0=0 +y_0=0 +datum=WGS84 +units=m', 1.0, 46.0],
  ['a conic of two parallels, no latitude of origin', '+proj=lcc +lat_1=49 +lat_2=44 +lon_0=3 +ellps=GRS80', 3.0, 46.5],
  ['a conic of one parallel, no latitude of origin', '+proj=lcc +lat_1=45 +lon_0=3 +ellps=GRS80', 3.0, 46.5],
  ['a conic without parallels', '+proj=lcc +ellps=GRS80', 3.0, 46.5],
  ['a conic of a latitude of origin only', '+proj=lcc +lat_0=45 +ellps=GRS80', 3.0, 46.5],
  ['a conic of opposite parallels', '+proj=lcc +lat_1=30 +lat_2=-30 +ellps=GRS80', 3.0, 46.5],
  ['a conic of a parallel at the pole', '+proj=lcc +lat_1=90 +lat_2=45 +ellps=GRS80', 3.0, 46.5],
  [
    'a polar stereographic of scale 1 at the pole',
    '+proj=stere +lat_0=90 +lon_0=-45 +k=1 +x_0=0 +y_0=0 +datum=WGS84',
    10.0,
    80.0,
  ],
  [
    'UPS north as PROJ 4 wrote EPSG:32661',
    '+proj=stere +lat_0=90 +lat_ts=90 +lon_0=0 +k=0.994 +x_0=2000000 +y_0=2000000 +ellps=WGS84 +datum=WGS84 +units=m +no_defs',
    10.0,
    84.0,
  ],
  [
    'International 1924 with a null shift, as PROJ 4 wrote EPSG:2984',
    '+proj=lcc +lat_1=-20.66666666666667 +lat_2=-22.33333333333333 +lat_0=-21.5 +lon_0=166 +x_0=400000 +y_0=300000 +ellps=intl +towgs84=0,0,0,0,0,0,0 +units=m +no_defs',
    166.45,
    -22.27,
  ],
  [
    'its ellipsoid by its axes',
    '+proj=lcc +lat_1=-20.66666666666667 +lat_2=-22.33333333333333 +lat_0=-21.5 +lon_0=166 +x_0=400000 +y_0=300000 +a=6378388 +rf=297 +towgs84=0,0,0,0,0,0,0 +units=m +no_defs',
    166.45,
    -22.27,
  ],
  [
    'a sphere with a null shift, as PROJ 4 wrote EPSG:4055',
    '+proj=longlat +a=6378137 +b=6378137 +towgs84=0,0,0,0,0,0,0 +no_defs',
    2.35,
    48.85,
  ],
  ['an oblique stereographic', '+proj=stere +lat_0=45 +lon_0=5 +k=1 +x_0=0 +y_0=0 +datum=WGS84', 5.0, 45.0],
  ['a transverse Mercator in kilometres', '+proj=tmerc +lon_0=3 +k=1 +ellps=GRS80 +units=km', 3.0, 45.0],
  ['a prime meridian of Paris', '+proj=lcc +lat_1=46.8 +lat_0=46.8 +lon_0=0 +ellps=GRS80 +pm=paris', 2.35, 46.8],
  ['not proj4', 'Lambert 93, more or less', 0, 0],
];

/**
 * Whether isard reads a definition: a Lambert conformal conic without a scale, a transverse Mercator or a UTM zone, a
 * polar stereographic, longitudes and latitudes, Web Mercator; on WGS 84's datum (the ellipsoid GRS 80 or WGS 84, no
 * `+towgs84` but a null one), in metres, on Greenwich. The rest is not read: another ellipsoid, another datum
 * (Belge 1972, OSGB36, NTF, ED50, GGRS87, CH1903+, Amersfoort), a scale on a conic (NTF's Lambert II), a conic PROJ
 * refuses too (its parallels opposite, absent or at a pole), US feet, kilometres, another method (oblique Mercator,
 * Lambert azimuthal, oblique stereographic), another prime meridian. A definition of crs.json is read.
 */
const EXPECTED: Record<string, { code: number | null } | null> = {
  'EPSG:3812': { code: null },
  'EPSG:31370': null,
  'EPSG:27700': null,
  'EPSG:27572': null,
  'EPSG:2056': null,
  'EPSG:2263': null,
  'EPSG:3035': null,
  'EPSG:28992': null,
  'EPSG:2100': null,
  'EPSG:23031': null,
  'EPSG:3857': { code: 3857 },
  'EPSG:4326': { code: 4326 },
  'NAD83, a null shift from WGS 84 in EPSG': { code: null },
  'GGRS87 by its name': null,
  'Lambert-93 by its code': { code: 2154 },
  "a Potree's UTM zone": { code: 32631 },
  'a UTM zone south': { code: 32740 },
  'ETRS89 / UTM 31 N as a transverse Mercator with a null shift': { code: 25831 },
  'Lambert-93 with its ellipsoid by its axes': { code: 2154 },
  'a conic of one parallel': { code: null },
  'a conic of two parallels, no latitude of origin': { code: null },
  'a conic of one parallel, no latitude of origin': { code: null },
  'a conic without parallels': null,
  'a conic of a latitude of origin only': null,
  'a conic of opposite parallels': null,
  'a conic of a parallel at the pole': null,
  'a polar stereographic of scale 1 at the pole': { code: null },
  'UPS north as PROJ 4 wrote EPSG:32661': { code: 32661 },
  'International 1924 with a null shift, as PROJ 4 wrote EPSG:2984': null,
  'its ellipsoid by its axes': null,
  'a sphere with a null shift, as PROJ 4 wrote EPSG:4055': null,
  'an oblique stereographic': null,
  'a transverse Mercator in kilometres': null,
  'a prime meridian of Paris': null,
  'not proj4': null,
};

const run = (command: string, args: string[], input = ''): string =>
  execFileSync(command, args, { input, stdio: ['pipe', 'pipe', 'pipe'] }).toString();

/** What PROJ computes with a definition (its datum shift left out): its parts as `proj` takes them */
const projArgs = (definition: string): string[] =>
  // PROJ reads `+init=epsg:N` only by its name
  run('projinfo', [definition.replace(/^\+init=epsg:/i, 'EPSG:'), '-o', 'PROJ', '-q', '--single-line'])
    .trim()
    .split(/\s+/)
    .filter((p) => !/^\+(towgs84|nadgrids|type=crs|no_defs|wktext)/.test(p));

/** The numbers in brackets on `proj -V`'s lines starting with a label, or the first after it */
const verbose = (text: string, label: string): number[] =>
  text
    .split('\n')
    .filter((line) => line.trim().startsWith(label))
    .map((line) => Number(/\[\s*(-?[\d.e-]+)\s*\]/.exec(line)?.[1] ?? line.split(':')[1]?.trim().split(/\s+/)[0]));

/** Where PROJ places points with a definition, their convergence (degrees) and scale */
const placed = (definition: string, points: Point[]) => {
  const args = projArgs(definition);

  // Longitudes and latitudes are themselves: `proj` computes no angular output
  if (args.includes('+proj=longlat')) {
    return points.map((p) => ({ lon: p.lon, lat: p.lat, x: p.lon, y: p.lat, convergence: 0, scale: 1 }));
  }

  const input = points.map((p) => `${p.lon} ${p.lat}\n`).join('');
  const xy = run('proj', ['-f', '%.6f', ...args], input)
    .trim()
    .split('\n')
    .map((line) => line.trim().split(/\s+/).map(Number));
  const text = run('proj', ['-V', ...args], input);
  const convergences = verbose(text, 'Convergence');
  const scales = verbose(text, 'Parallel scale (k)');

  return points.map((p, i) => ({
    lon: p.lon,
    lat: p.lat,
    x: xy[i]?.[0] ?? Number.NaN,
    y: xy[i]?.[1] ?? Number.NaN,
    convergence: convergences[i] ?? Number.NaN,
    scale: scales[i] ?? Number.NaN,
  }));
};

const caseOf = (what: string, definition: string, expected: { code: number | null } | null, points: Point[]) => ({
  what,
  definition,
  read: expected !== null,
  code: expected?.code ?? null,
  points: expected === null ? [] : placed(definition, points),
});

/** What `EXPECTED` says of a case: one missing or misspelled there is not a definition isard must refuse */
const expectedOf = (what: string): { code: number | null } | null => {
  const expected = EXPECTED[what];

  if (expected === undefined) throw new Error(`"${what}" is not in EXPECTED`);

  return expected;
};

const builtIn = Object.entries(crs.definitions).map(([code, definition]) =>
  caseOf(
    `EPSG:${code} as crs.json writes it`,
    definition,
    { code: Number(code) },
    crs.points.filter((p) => p.code === Number(code)),
  ),
);
const others = OTHERS.map(([code, lon, lat]) => {
  const definition = run('projinfo', [`EPSG:${code}`, '-o', 'PROJ', '-q', '--single-line']).trim();

  return caseOf(`EPSG:${code} as PROJ writes it`, definition, expectedOf(`EPSG:${code}`), [{ lon, lat }]);
});
const written = WRITTEN.map(([what, definition, lon, lat]) =>
  caseOf(what, definition, expectedOf(what), [{ lon, lat }]),
);
const cases = [...builtIn, ...others, ...written];

writeFileSync(
  join(root, 'tests/fixtures/proj4.json'),
  `${JSON.stringify(
    {
      generator: `scripts/test/proj4-fixture.ts: proj4 definitions, \`read\` whether isard must read them and \`code\` the built-in EPSG code they are (the script's table), each point's \`x\`, \`y\`, \`convergence\` (degrees) and \`scale\` from ${projRelease()} (\`proj\`, \`proj -V\`)`,
      tolerance: { metres: 1e-3, convergence: 1e-6, scale: 1e-7 },
      cases,
    },
    null,
    2,
  )}\n`,
);
console.log(`tests/fixtures/proj4.json: ${cases.length} cases`);
