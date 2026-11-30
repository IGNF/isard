/**
 * Writes tests/fixtures/wkt.json, read by isard-geodesy's tests (crates/domain/geodesy/tests/wkt.rs) and the SDK's
 * (packages/typescript/test/geodesy/contracts.test.ts): each CRS's WKT as PROJ writes it (`projinfo EPSG:<code> -o
 * WKT1_GDAL|WKT1_ESRI|WKT2_2019`, and the same without its AUTHORITY and ID), what isard must read of it (`EXPECTED`
 * below: a name, `projection` for one made from its parameters, null for one isard does not place), whether its axes
 * put the latitude first, and where PROJ places a point with its projection (`projinfo <wkt> -o PROJ`, its datum shift
 * left out, then `proj`).
 *
 *   bun scripts/test/wkt-fixture.ts          PROJ's `projinfo` and `proj` on the PATH
 */

import { execFileSync } from 'node:child_process';
import { writeFileSync } from 'node:fs';
import { join } from 'node:path';

const root = join(import.meta.dir, '../..');

/** A CRS and a point in its area */
const CRSS: [code: number, lon: number, lat: number][] = [
  [2154, 2.3461, 48.8462],
  [3949, 4.8357, 45.764],
  [32631, 2.2945, 48.8584],
  [32740, 55.45, -20.88],
  [25832, 9.99, 53.55],
  [2975, 55.45, -20.88],
  [5490, -61.53, 16.24],
  [3857, 2.35, 48.85],
  [4326, 2.35, 48.85],
  [4171, 2.35, 48.85],
  [27572, 2.35, 48.85],
  [3413, -45.0, 75.0],
  [2056, 7.44, 46.95],
  [31370, 4.35, 50.85],
  [3035, 10.0, 52.0],
  [28992, 5.39, 52.16],
  [32661, 0.0, 85.0],
  [2100, 23.72, 37.98],
  [23031, 2.35, 48.85],
  [2263, -73.98, 40.75],
];
const VARIANTS = ['WKT1_GDAL', 'WKT1_GDAL without its codes', 'WKT1_ESRI', 'WKT2_2019', 'WKT2_2019 without its codes'];

/**
 * What isard reads where a WKT has no code of its own to name (its codes are read as they are: `EPSG:<code>`).
 * Without codes: Lambert-93 by its name; a conic (one or two parallels, no scale) or a transverse Mercator from its
 * parameters, on a datum taken as WGS 84's; Web Mercator by ESRI's name; longitudes and latitudes on WGS 84's datum.
 * Not placed: another datum (ED50, Belge 1972, CH1903+, Amersfoort, NTF, GGRS87 with its shift), another prime
 * meridian, US feet, another method (oblique, azimuthal, polar), WKT2 without codes
 */
const EXPECTED: Record<string, string | null> = {
  '2154 WKT1_GDAL without its codes': 'EPSG:2154',
  '2154 WKT1_ESRI': 'EPSG:2154',
  '2154 WKT2_2019 without its codes': 'EPSG:2154',
  '3949 WKT1_GDAL without its codes': 'projection',
  '3949 WKT1_ESRI': 'projection',
  '32631 WKT1_GDAL without its codes': 'projection',
  '32631 WKT1_ESRI': 'projection',
  '32740 WKT1_GDAL without its codes': 'projection',
  '32740 WKT1_ESRI': 'projection',
  '25832 WKT1_GDAL without its codes': 'projection',
  '25832 WKT1_ESRI': 'projection',
  '2975 WKT1_GDAL without its codes': 'projection',
  '2975 WKT1_ESRI': 'projection',
  '5490 WKT1_GDAL without its codes': 'projection',
  '5490 WKT1_ESRI': 'projection',
  '3857 WKT1_ESRI': 'EPSG:3857',
  '4326 WKT1_GDAL without its codes': 'EPSG:4326',
  '4326 WKT1_ESRI': 'EPSG:4326',
  '4326 WKT2_2019 without its codes': 'EPSG:4326',
  '4171 WKT1_GDAL without its codes': 'EPSG:4326',
  '4171 WKT1_ESRI': 'EPSG:4326',
  '4171 WKT2_2019 without its codes': 'EPSG:4326',
  '2100 WKT1_GDAL without its codes': 'projection',
  '2100 WKT1_ESRI': 'projection',
};

/** Whether the axes put the latitude first: EPSG's geographic CRSs as WKT2 writes them */
const LATITUDE_FIRST = new Set([
  '4326 WKT2_2019',
  '4326 WKT2_2019 without its codes',
  '4171 WKT2_2019',
  '4171 WKT2_2019 without its codes',
]);

const projinfo = (definition: string, output: string): string =>
  execFileSync('projinfo', [definition, '-o', output, '-q', '--single-line'], { stdio: ['ignore', 'pipe', 'pipe'] })
    .toString()
    .trim();

/** Without its codes: its AUTHORITY[…] and ID[…] removed, nested ones included */
const withoutCodes = (wkt: string): string => wkt.replace(/,(AUTHORITY|ID)\["[^"]*",[^\]]*\]/g, '');

/** PROJ's easting and northing of a point with a WKT's projection, its datum shift left out */
const placed = (wkt: string, lon: number, lat: number): [number, number] => {
  const definition = projinfo(wkt, 'PROJ')
    .split(/\s+/)
    .filter((p) => !/^\+(towgs84|nadgrids|type=crs|axis|no_defs)/.test(p));
  const [x = Number.NaN, y = Number.NaN] = execFileSync('proj', ['-f', '%.6f', ...definition], {
    input: `${lon} ${lat}\n`,
  })
    .toString()
    .trim()
    .split(/\s+/)
    .map(Number);

  return [x, y];
};

/** A case: its expectation, and PROJ's point for a projection made */
const caseOf = (what: string, wkt: string, read: string | null, latitudeFirst: boolean, lon: number, lat: number) => {
  const xy = read === 'projection' ? placed(wkt, lon, lat) : undefined;

  return { what, wkt, read, latitudeFirst, lon, lat, ...(xy ? { x: xy[0], y: xy[1] } : {}) };
};

const cases = CRSS.flatMap(([code, lon, lat]) =>
  VARIANTS.flatMap((variant) => {
    const flavour = variant.split(' ')[0] ?? variant;
    const written = projinfo(`EPSG:${code}`, flavour);
    const wkt = variant.endsWith('without its codes') ? withoutCodes(written) : written;
    const key = `${code} ${variant}`;
    // A WKT that names its code is read by it; one whose codes were already none (ESRI's) is the same case once
    const named = /(AUTHORITY|ID)\["EPSG"/.test(wkt);

    if (variant.endsWith('without its codes') && wkt === written) return [];

    return [
      caseOf(
        `EPSG:${code} as ${variant}`,
        wkt,
        named ? `EPSG:${code}` : (EXPECTED[key] ?? null),
        LATITUDE_FIRST.has(key),
        lon,
        lat,
      ),
    ];
  }),
);

/** The cases the SDK's shapefile tests held */
const HAND_WRITTEN: [what: string, wkt: string, read: string | null, latitudeFirst: boolean][] = [
  [
    'Lambert-93 by its code',
    'PROJCS["RGF93 / Lambert-93",GEOGCS["RGF93"],AUTHORITY["EPSG","2154"]]',
    'EPSG:2154',
    false,
  ],
  ["Lambert-93 by ESRI's name", 'PROJCS["RGF93_Lambert_93",GEOGCS["GCS_RGF_1993"]]', 'EPSG:2154', false],
  ['a geographic CRS without a code, on WGS 84', 'GEOGCS["GCS_WGS_1984",DATUM["D_WGS_1984"]]', 'EPSG:4326', false],
  [
    'CC49 made from its parameters',
    'PROJCS["RGF93_CC49",GEOGCS["GCS_RGF_1993",DATUM["D_RGF_1993",SPHEROID["GRS_1980",6378137.0,298.257222101]],PRIMEM["Greenwich",0.0],UNIT["Degree",0.0174532925199433]],PROJECTION["Lambert_Conformal_Conic"],PARAMETER["False_Easting",1700000.0],PARAMETER["False_Northing",8200000.0],PARAMETER["Central_Meridian",3.0],PARAMETER["Standard_Parallel_1",48.25],PARAMETER["Standard_Parallel_2",49.75],PARAMETER["Latitude_Of_Origin",49.0],UNIT["Meter",1.0]]',
    'projection',
    false,
  ],
  [
    'latitude first, by its axes',
    'GEOGCS["WGS 84",DATUM["WGS_1984",SPHEROID["WGS 84",6378137,298.257223563]],AXIS["Latitude",NORTH],AXIS["Longitude",EAST],AUTHORITY["EPSG","4326"]]',
    'EPSG:4326',
    true,
  ],
  ['a name as an EPSG one', 'PROJCS["EPSG:32631",GEOGCS["WGS 84"]]', 'EPSG:32631', false],
  ['not WKT', 'Lambert 93, more or less', null, false],
];

writeFileSync(
  join(root, 'tests/fixtures/wkt.json'),
  `${JSON.stringify(
    {
      generator:
        "scripts/test/wkt-fixture.ts: each CRS's WKT from PROJ 9.8 (`projinfo`), with and without its codes; `read` what isard must read (the script's EPSG table), `latitudeFirst` whether its axes say so, `x`, `y` where PROJ places `lon`, `lat` with the WKT's projection (its datum shift left out), for a projection made",
      tolerance: 1e-3,
      cases: [...cases, ...HAND_WRITTEN.map(([what, wkt, read, first]) => caseOf(what, wkt, read, first, 3.1, 49.2))],
    },
    null,
    2,
  )}\n`,
);
console.log(`tests/fixtures/wkt.json: ${cases.length + HAND_WRITTEN.length} cases`);
