/**
 * Writes tests/fixtures/mgrs.json, read by isard-geodesy's tests (crates/domain/geodesy/tests/mgrs.rs) and the SDK's
 * (packages/typescript/test/geodesy/contracts.test.ts), from references outside isard:
 *
 * - each position's UTM zone easting and northing from PROJ (`proj +proj=utm +zone=zz [+south] +datum=WGS84`);
 * - its MGRS texts with 0 to 5 digits from proj4js's `mgrs` package (a dev dependency);
 * - each text read back: the middle of the square it names, from PROJ's inverse (`proj -I`) of the square's middle;
 * - the texts and positions that must be refused, and the tolerances.
 *
 *   bun scripts/test/mgrs-fixture.ts          PROJ's `proj` on the PATH
 */

import { execFileSync } from 'node:child_process';
import { readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { forward } from 'mgrs';
import { projRelease } from './proj.ts';

/** The version of the `mgrs` package the texts are written with */
const { version: mgrsVersion }: { version: string } = JSON.parse(
  readFileSync(Bun.resolveSync('mgrs/package.json', import.meta.dir), 'utf8'),
);
const root = join(import.meta.dir, '../..');

/** The places, Norway's and Svalbard's exceptions, the bands' ends, the equator, a zone's edge, the antimeridian */
const PLACES: [place: string, lon: number, lat: number][] = [
  ['the Eiffel Tower', 2.2945, 48.8584],
  ['the Washington Monument', -77.0365, 38.8895],
  ['the Sydney Opera House (south, an even zone)', 151.2153, -33.8568],
  ['Christ the Redeemer', -43.2105, -22.9519],
  ['Bergen (Norway, 32 V)', 5.33, 60.39],
  ['Norway at 3° E (32 V from its western edge)', 3.0, 56.0],
  ['Svalbard, 31 X', 5.0, 78.0],
  ['Svalbard, 33 X', 15.0, 78.0],
  ['Svalbard, 35 X', 25.0, 78.0],
  ['Svalbard, 37 X', 38.0, 78.0],
  ['band C (79.5° S)', 10.0, -79.5],
  ['band X near 84° N', -30.0, 83.9],
  ['just north of the equator', 0.5, 0.0001],
  ['just south of the equator', 0.5, -0.0001],
  ['on a zone edge (6° E)', 6.0, 45.0],
  ['the antimeridian (zone 1)', -180.0, 10.0],
  ['the last zone', 179.99, -10.0],
  ['Réunion', 55.45, -20.88],
  ['Tahiti', -149.43, -17.65],
  ['Mount Everest', 86.925, 27.9881],
  ['Brest, on a band edge (48° N)', -4.49, 48.0],
];

/** The UTM zone of a position, as the MGRS standard numbers them (Norway's and Svalbard's exceptions) */
const zoneOf = (lon: number, lat: number): number => {
  if (lat >= 56 && lat < 64 && lon >= 3 && lon < 12) return 32;
  // Svalbard: 31 X to 9° E, 33 X to 21°, 35 X to 33°, 37 X to 42°
  if (lat >= 72 && lat < 84 && lon >= 0 && lon < 42) return [9, 21, 33, 42].findIndex((east) => lon < east) * 2 + 31;

  return Math.min(60, Math.floor(((((lon + 180) % 360) + 360) % 360) / 6) + 1);
};

/** PROJ forward (or `inverse`) in a UTM zone of WGS 84 */
const proj = (zone: number, south: boolean, x: number, y: number, inverse = false): [number, number] => {
  const args = [
    ...(inverse ? ['-I', '-f', '%.12f'] : ['-f', '%.6f']),
    '+proj=utm',
    `+zone=${zone}`,
    ...(south ? ['+south'] : []),
    '+datum=WGS84',
  ];
  const [a = Number.NaN, b = Number.NaN] = execFileSync('proj', args, { input: `${x} ${y}\n` })
    .toString()
    .trim()
    .split(/\s+/)
    .map(Number);

  return [a, b];
};

/** `31UDQ4825211954` as isard writes it, `31U DQ 48252 11954` */
const spaced = (text: string): string => {
  const found = /^(\d{1,2}[A-Z])([A-Z]{2})(\d*)$/.exec(text);

  if (!found) throw new Error(`mgrs wrote ${text}`);

  const [, zone = '', square = '', digits = ''] = found;
  const half = digits.length / 2;

  return digits ? `${zone} ${square} ${digits.slice(0, half)} ${digits.slice(half)}` : `${zone} ${square}`;
};

const positions = PLACES.map(([place, lon, lat]) => {
  const zone = zoneOf(lon, lat);
  const south = lat < 0;
  const [easting, northing] = proj(zone, south, lon, lat);

  return {
    place,
    lon,
    lat,
    zone,
    hemisphere: south ? 'S' : 'N',
    easting,
    northing,
    mgrs: [0, 1, 2, 3, 4, 5].map((digits) => spaced(forward([lon, lat], digits))),
  };
});

/** A text read: the middle of its square, the square's corner taken from the position's own UTM */
const texts = positions.flatMap((p) =>
  [5, 3, 1, 0].map((digits) => {
    const precision = 10 ** (5 - digits);
    const middle = (value: number) => Math.floor(value / precision) * precision + precision / 2;
    const [lon, lat] = proj(p.zone, p.hemisphere === 'S', middle(p.easting), middle(p.northing), true);

    return { text: p.mgrs[digits] ?? '', lon, lat, precision };
  }),
);
// Written together and in lower case, read the same
const compact = texts
  .filter(({ precision }) => precision === 1)
  .map((t) => ({ ...t, text: t.text.replace(/ /g, '').toLowerCase() }));

writeFileSync(
  join(root, 'tests/fixtures/mgrs.json'),
  `${JSON.stringify(
    {
      generator: `scripts/test/mgrs-fixture.ts: UTM from ${projRelease()} (\`proj +proj=utm\`), the MGRS texts from proj4js's \`mgrs\` package ${mgrsVersion}, each text's square middle back to longitude and latitude by PROJ (\`proj -I\`)`,
      tolerances: { metres: 1e-3, degrees: 1e-8 },
      positions,
      texts: [...texts, ...compact],
      invalid: [
        'Paris',
        '31U DQ 482 11',
        '31U DQ 1 234',
        '61U DQ',
        '0U DQ',
        '31I DQ',
        '031U DQ',
        '31U DQ 1 2 3',
        '31U DQ 123456 123456',
        '32X NA',
        'ZAH 12345 12345',
        '31N DQ',
        '',
      ],
      outOfRange: [
        [0, 85],
        [0, -80.5],
      ],
      noSuchZone: [0, 61, 4294967295],
    },
    null,
    2,
  )}\n`,
);
console.log(`tests/fixtures/mgrs.json: ${positions.length} positions, ${texts.length} texts`);
