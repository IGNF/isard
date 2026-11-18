/**
 * The reference points of the built-in projections (`tests/fixtures/crs.json`), computed with PROJ: for each CRS,
 * longitudes and latitudes with their easting, northing and meridians' convergence. Read by the Rust tests of the flat
 * views (`crates/core/src/view/camera/reference.rs`) and the `bun test` of the data's CRSs
 * (`packages/typescript/test/data/crs.test.ts`), so that the two places the projections are written in agree.
 *
 * `bun scripts/crs-fixture.ts` writes the file again (PROJ's `projinfo` and `proj` on the PATH): each CRS's definition
 * from `projinfo EPSG:<code> -o PROJ`, its datum shift left out (WGS 84, ETRS89 and RGF93 are taken as one datum), then
 * `proj -f %.6f` for the easting and northing (to the micrometre, always easting first whatever the CRS's axes' order)
 * and `proj -V` for the convergence (degrees, to 1e-8).
 */
import { writeFileSync } from 'node:fs';
import { join } from 'node:path';

/** Longitude, latitude (degrees) */
type Point = [lon: number, lat: number];

/** The points of each CRS: places it is used for, its origin, the edges of its zone */
const POINTS: Record<number, Point[]> = {
  // Lambert-93: the Panthéon, the natural origin, Brest, Nice, Bastia, Strasbourg, Dunkirk, Bonifacio
  2154: [
    [2.3461, 48.8462],
    [3, 46.5],
    [-4.4861, 48.3904],
    [7.262, 43.7102],
    [9.45, 42.7],
    [7.7521, 48.5734],
    [2.3768, 51.0344],
    [9.1592, 41.3874],
  ],
  // The CC zones: each one's origin, a city in its band, a point far west or east of its central meridian
  3942: [
    [3, 42],
    [2.8948, 42.6887],
    [9.5, 42.4],
  ],
  3943: [
    [3, 43],
    [3.8767, 43.6108],
    [-1.5, 43.4],
  ],
  3944: [
    [3, 44],
    [1.4442, 43.6047],
    [7.4, 43.8],
  ],
  3945: [
    [3, 45],
    [-0.5792, 44.8378],
    [7, 45.5],
  ],
  3946: [
    [3, 46],
    [4.8357, 45.764],
    [-1.2, 46.2],
  ],
  3947: [
    [3, 47],
    [-1.5536, 47.2184],
    [7.3, 47.7],
  ],
  3948: [
    [3, 48],
    [-1.6778, 48.1173],
    [-4.7, 48.4],
  ],
  3949: [
    [3, 49],
    [2.3461, 48.8462],
    [8.2, 49.1],
  ],
  3950: [
    [3, 50],
    [3.0573, 50.6292],
    [1.6, 50.9],
  ],
  // UTM of WGS 84: Paris (31N), the equator on 15° E (33N), Lima (18S), near the antimeridian (1N, 60N), 6° off the
  // central meridian (31N), New Zealand (60S), Samoa (1S), Pointe-à-Pitre (20N), Saint-Denis of Réunion (40S)
  32631: [
    [2.3461, 48.8462],
    [9, 45],
  ],
  32633: [[15, 0]],
  32718: [[-77.0428, -12.0464]],
  32601: [[-179, 60]],
  32660: [[178, 52]],
  32760: [[175, -45]],
  32701: [[-171, -14]],
  32620: [[-61.5333, 16.2411]],
  32740: [[55.4504, -20.8789]],
  // UTM of ETRS89: Las Palmas (28N), Madrid (30N), Munich (32N), a central meridian (38N)
  25828: [[-15.4363, 28.1235]],
  25830: [[-3.7038, 40.4168]],
  25832: [[11.582, 48.1351]],
  25838: [[45, 55.75]],
  // The overseas territories: the Antilles (Pointe-à-Pitre, Fort-de-France, the zone's meridian), French Guiana
  // (Cayenne, Saint-Laurent-du-Maroni), Réunion (Saint-Denis, Saint-Pierre, the zone's meridian), Mayotte
  // (Mamoudzou), Saint Pierre and Miquelon (Saint-Pierre)
  5490: [
    [-61.5333, 16.2411],
    [-61.0588, 14.6161],
    [-63, 18],
  ],
  2972: [
    [-52.3135, 4.9224],
    [-54.03, 5.5],
  ],
  2975: [
    [55.4504, -20.8789],
    [55.4781, -21.3393],
    [57, -21],
  ],
  4471: [[45.2279, -12.7806]],
  4467: [[-56.1773, 46.7811]],
  // The polar stereographic grids: NSIDC's north, the Arctic's, the Antarctic's, the Universal Polar Stereographic's
  3413: [
    [-45, 75],
    [15.6, 78.2],
    [-51.7216, 64.1814],
    [100, 80],
  ],
  3995: [
    [0, 85],
    [90, 75],
    [-150, 71],
    [15.6, 78.2],
  ],
  3031: [
    [166.67, -77.85],
    [-60, -65],
    [0, -71],
    [90, -85],
  ],
  32661: [
    [0, 85],
    [-45, 75],
    [120, 87],
  ],
  32761: [
    [30, -80],
    [-120, -85],
    [166.67, -77.85],
  ],
};

/** A command's output; throws if it fails */
const run = (command: string[], input: string): string => {
  const out = Bun.spawnSync(command, { stdin: Buffer.from(input) });

  if (out.exitCode !== 0) throw new Error(`${command.join(' ')}: ${out.stderr.toString()}`);

  return out.stdout.toString();
};

/** PROJ's release (`proj` alone prints it on the error output, then fails) */
const version = (): string =>
  Bun.spawnSync(['proj']).stderr.toString().split('\n')[0]?.replace('Rel.', 'PROJ').trim() ?? 'PROJ';

/** A CRS's projection as PROJ defines it, without its datum shift (a null one) or what `proj` does not take */
const definition = (code: number): string[] =>
  run(['projinfo', `EPSG:${code}`, '-o', 'PROJ', '-q'], '')
    .trim()
    .split(/\s+/)
    .filter((term) => !/^\+(towgs84|type|no_defs|units)\b/.test(term));

const points = Object.entries(POINTS).flatMap(([key, lonLats]) => {
  const code = Number(key);
  const proj = definition(code);
  const input = lonLats.map(([lon, lat]) => `${lon} ${lat}`).join('\n');
  const xy = run(['proj', '-f', '%.6f', ...proj], input)
    .trim()
    .split('\n')
    .map((line) => line.split(/\s+/).map(Number));
  const convergences = [...run(['proj', '-V', ...proj], input).matchAll(/Convergence : .*\[ (\S+) \]/g)].map((m) =>
    Number(m[1]),
  );

  return lonLats.map(([lon, lat], i) => ({
    code,
    lon,
    lat,
    x: xy[i]?.[0],
    y: xy[i]?.[1],
    convergence: convergences[i],
  }));
});
const definitions = Object.fromEntries(Object.keys(POINTS).map((code) => [code, definition(Number(code)).join(' ')]));
const file = join(import.meta.dir, '..', 'tests', 'fixtures', 'crs.json');

writeFileSync(
  file,
  `${JSON.stringify({ generator: `bun scripts/crs-fixture.ts, ${version()}`, definitions, points }, null, 2)}\n`,
);
console.log(`${points.length} points of ${Object.keys(POINTS).length} CRSs written to ${file}`);
