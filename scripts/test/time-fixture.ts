/**
 * Writes the map's time contracts, read by isard-map's tests (crates/domain/map/tests/), the weather crate's
 * (crates/domain/layers/tests/fields_cf_dates.rs) and, for the sun, the SDK's
 * (packages/typescript/test/map/time-contracts.test.ts), from references outside isard:
 *
 * - `tests/fixtures/cf-dates.json`: each GRIB2 message's validity time of `crates/domain/layers/data/fields/` as ecCodes
 *   reads it (`validityDate`, `validityTime`), the NetCDF file's times and CF units as cftime reads them
 *   (`num2date`, the proleptic Gregorian calendar), those cftime does not read, or not whole, as UDUNITS does (the
 *   reference CF names for the units, through cf-units), and civil dates as Python's `datetime` counts them;
 * - `tests/fixtures/sun.json`: the sun's azimuth and elevation (topocentric, without refraction) at 200 dates and places
 *   from 1950 to 2050, poles included, by pvlib's `spa`, NREL's Solar Position Algorithm (Reda & Andreas 2004);
 * - `tests/fixtures/dates.json`: the dates a feature's property is read as, by the JavaScript engine's `Date.parse`
 *   (Bun's, in UTC), with the differences isard's reading keeps written beside them.
 *
 * `tests/fixtures/clock.json` (the map's clock, what it does frame by frame) was recorded from the clock in
 * TypeScript (`packages/typescript/src/map/clock.ts` at 45652826) before it was ported: it is not written again here.
 *
 *   bun scripts/test/time-fixture.ts          PYTHON (default python3) with eccodes, cftime, cf-units, netCDF4, pvlib
 */

import { execFileSync } from 'node:child_process';
import { readdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';

const root = join(import.meta.dir, '../..');
const weather = join(root, 'crates/domain/layers/data/fields');

/** CF units read by cftime: each at a few values */
const UNITS = [
  'hours since 2026-10-22 00:00:00',
  'hours since 2026-10-22T06:00:00',
  'days since 1970-01-01T00:00Z',
  'seconds since 1970-01-01 00:00:00 UTC',
  'minutes since 1970-01-01 01:00 +01:00',
  'seconds since 1970-01-01 00:00:00 -03:30',
  'days since 1970-01-02',
  'hours since 1900-01-01',
  'days since 0001-01-01',
  'minutes since 2000-02-29 12:30',
  'hours since 1970-1-1 0:0:0',
  'days since 1-1-1',
  'hours since 1970-01-01T06:00z',
  'hours since 1970-01-01 06:00:00 GMT',
];

/** CF units read by UDUNITS alone: a date of digits, which cftime refuses, an hour without minutes, which it leaves
 * out */
const UDUNITS_UNITS = ['days since 19700101', 'hours since 20261022 06:00:00', 'hours since 1970-01-01 06'];

/** Texts that are not a time's units: isard reads none of them */
const NOT_UNITS = [
  'm s-1',
  'fortnights since 1970-01-01',
  'hours since 2026-13-01',
  'hours since 2026-01-32',
  'hours since 1970-01-01 25:00',
  'days since 1970-01-01/1980-01-01',
  'days since 19701301',
  'K',
];

/** Civil dates and seconds into the day: leap days, a century that is not a leap year, before 1970, year 1 */
const CIVIL: [number, number, number, number][] = [
  [1970, 1, 1, 0],
  [1969, 12, 31, 0],
  [2000, 2, 29, 48_600],
  [2026, 10, 22, 0],
  [2100, 2, 28, 3_600],
  [2100, 3, 1, 0],
  [1600, 3, 1, 59],
  [1, 1, 1, 0],
  [9999, 12, 31, 86_399],
];

const PYTHON = `
import calendar, datetime, json, math, random, sys
import cf_units, cftime, eccodes, netCDF4, numpy as np, pvlib.spa as spa

args = json.loads(sys.argv[1])
EPOCH = datetime.datetime(1970, 1, 1)
ms = lambda d: (d - EPOCH) // datetime.timedelta(microseconds=1) / 1000

grib = []
for name in args['gribs']:
    times = []
    with open(args['weather'] + '/' + name, 'rb') as f:
        while (h := eccodes.codes_grib_new_from_file(f)) is not None:
            date, time = eccodes.codes_get(h, 'validityDate'), eccodes.codes_get(h, 'validityTime')
            d = datetime.datetime(date // 10000, date // 100 % 100, date % 100, time // 100, time % 100)
            times.append(ms(d))
            eccodes.codes_release(h)
    grib.append({'file': name, 'times': times})

netcdf = []
for name in args['netcdfs']:
    ds = netCDF4.Dataset(args['weather'] + '/' + name)
    for v in ds.variables.values():
        units = getattr(v, 'units', '')
        if ' since ' not in units:
            continue
        values = [float(x) for x in v[:].flatten()]
        dates = cftime.num2date(values, units, calendar='proleptic_gregorian', only_use_python_datetimes=True)
        netcdf.append({'file': name, 'variable': v.name, 'units': units, 'values': values, 'times': [ms(d) for d in dates]})

units = []
for text in args['units']:
    # Each value whose date Python's datetime holds (years 1 to 9999)
    values, times = [], []
    for value in [0.0, 1.5, -2.0, 100.0]:
        try:
            times.append(ms(cftime.num2date(value, text, calendar='proleptic_gregorian', only_use_python_datetimes=True)))
            values.append(value)
        except ValueError:
            pass
    units.append({'units': text, 'values': values, 'times': times})

milliseconds = cf_units.Unit('milliseconds since 1970-01-01')
for text in args['udunitsUnits']:
    values = [0.0, 1.5, -2.0, 100.0]
    unit = cf_units.Unit(text)
    units.append({'units': text, 'values': values, 'times': [round(float(unit.convert(v, milliseconds)), 3) for v in values]})

civil = [{'date': c, 'millis': ms(datetime.datetime(c[0], c[1], c[2]) + datetime.timedelta(seconds=c[3]))} for c in args['civil']]

places = [('Paris', 2.35, 48.85), ('Quito, on the equator', -78.47, -0.18), ('Sydney', 151.21, -33.87),
          ('Reykjavik', -21.94, 64.15), ('Tahiti', -149.43, -17.65), ('Longyearbyen', 15.63, 78.22),
          ('the South Pole', 0.0, -89.99), ('the North Pole', 0.0, 89.99), ('the antimeridian', 180.0, 10.0),
          ('Nouméa', 166.46, -22.27)]
rng = random.Random(8)
start, end = calendar.timegm((1950, 1, 1, 0, 0, 0)), calendar.timegm((2050, 12, 31, 0, 0, 0))
sun = []
for i in range(200):
    place, lon, lat = places[i % len(places)]
    t = rng.randrange(start, end)
    year = datetime.datetime.fromtimestamp(t, datetime.timezone.utc)
    delta_t = float(spa.calculate_deltat(year.year, year.month))
    _, _, _, e0, phi, _ = spa.solar_position_numpy(np.array([float(t)]), lat, lon, 0.0, 1013.25, 12.0, delta_t, 0.5667, numthreads=1)
    sun.append({'place': place, 'lon': lon, 'lat': lat, 'time': t * 1000, 'azimuth': round(float(phi[0]), 6), 'altitude': round(float(e0[0]), 6)})

print(json.dumps({'grib': grib, 'netcdf': netcdf, 'units': units, 'civil': civil, 'sun': sun,
                  'versions': {'eccodes': eccodes.codes_get_api_version(), 'cftime': cftime.__version__, 'cfUnits': cf_units.__version__}}))
`;

const python = process.env.PYTHON ?? 'python3';
const reference = JSON.parse(
  execFileSync(
    python,
    [
      '-I',
      '-c',
      PYTHON,
      JSON.stringify({
        weather,
        gribs: readdirSync(weather).filter((f) => f.endsWith('.grib2')),
        netcdfs: readdirSync(weather).filter((f) => f.endsWith('.nc')),
        units: UNITS,
        udunitsUnits: UDUNITS_UNITS,
        civil: CIVIL,
      }),
    ],
    { encoding: 'utf8', maxBuffer: 1 << 26 },
  ),
);

const write = (name: string, value: unknown) => {
  writeFileSync(join(root, 'tests/fixtures', name), `${JSON.stringify(value, null, 2)}\n`);
  console.log(`tests/fixtures/${name} written`);
};

write('cf-dates.json', {
  generator: `scripts/test/time-fixture.ts: GRIB2 validity times from ecCodes ${reference.versions.eccodes} (validityDate, validityTime), the NetCDF times and the CF units from cftime ${reference.versions.cftime} (num2date, calendar proleptic_gregorian), those with a date of digits or an hour alone from UDUNITS (cf-units ${reference.versions.cfUnits}), the civil dates from Python's datetime`,
  tolerances: { milliseconds: 0.001 },
  grib: reference.grib,
  netcdf: reference.netcdf,
  units: reference.units,
  notUnits: NOT_UNITS,
  civil: reference.civil,
});

write('sun.json', {
  generator:
    "scripts/test/time-fixture.ts: pvlib's `spa.solar_position_numpy`, NREL's Solar Position Algorithm (Reda & Andreas 2004, the reference of NREL's spa.c) in Python, at sea level, ΔT from `spa.calculate_deltat`; the topocentric elevation without refraction and the azimuth clockwise from north",
  tolerances: {
    degrees: 0.05,
    note: 'the angle between the two directions on the sky (the azimuth alone is meaningless near the zenith and at the poles)',
  },
  positions: reference.sun,
});

// The JavaScript engine's own reading of the dates: its time zone UTC, so that a date without a zone reads the same
// everywhere
process.env.TZ = 'UTC';

/** A property's values */
const VALUES: (string | number)[] = [
  1950,
  -500,
  9999,
  10_000,
  44,
  1_700_000_000_000,
  '2006',
  '-0044',
  ' 1999 ',
  '1999-12-31',
  '2020-03',
  '2020-03-07T10:20:30Z',
  '2020-03-07T10:20:30.123+02:00',
  '2020-03-07T10:20:30-05:30',
  '2020-03-07T10:20:30+0200',
  '2020-03-07T10:20',
  '2020-03-07T10:20:30',
  '2020-03-07 10:20:30Z',
  '+002020-03-07T00:00:00Z',
  '-000044-03-15T00:00:00Z',
  '-000044-03-15',
  '0044',
  '20200307',
  '1583576430000',
  '2020-02-30',
  '2020-13-01',
  'March 7, 2020',
  '2020/03/07',
  '2020-03-07Z',
  '2020-03-07 10:20:30 GMT',
  '2020-03-07t10:20:30z',
  '2020-3-7',
  '2020-03-07 10:20:30 +02:zz',
  '2020-03-07T25:00',
  '-631152000000',
  '+20200307',
  '-44-03-15',
  '44-03-15',
  '1900-05-10/1950-05-10',
  '1900-1950',
  '1900 1950',
  '1900 12',
  '2020-03/07',
  '2020-003',
  '2020.03.07',
  '2020-03-07 10:20 PM',
  '07/03/20',
  '15/06/12',
  '07/03/2020',
  '7 March 2020',
  'Mar 2020',
  'c. 1900',
  'Sat, 07 Mar 2020 10:20:30 GMT',
  'soon',
  '',
  '   ',
];

/** The first of January of the year 44 (`Date.UTC` takes a year before 100 as one of the 1900s) */
const YEAR_44 = new Date(Date.UTC(2000, 0, 1)).setUTCFullYear(44);

/** What isard reads otherwise, in milliseconds (null: no date). A year before 100 is that year, not one of the 1900s; a
 * date with its month in letters, or its day or month first, is none: what `Date.parse` reads there depends on the
 * browser, and `07/03/2020` on the country. None either for a year of two digits before a month, dots or two separators
 * mixed, a month of three digits (`2020-003`, ISO 8601's third day of the year), a time of day on twelve hours */
const READ_OTHERWISE = new Map<string | number, number | null>([
  [44, YEAR_44],
  ['0044', YEAR_44],
  ['March 7, 2020', null],
  ['07/03/2020', null],
  ['7 March 2020', null],
  ['Mar 2020', null],
  ['c. 1900', null],
  ['-44-03-15', null],
  ['44-03-15', null],
  ['1900 12', null],
  ['2020-03/07', null],
  ['2020-003', null],
  ['2020.03.07', null],
  ['2020-03-07 10:20 PM', null],
  ['07/03/20', null],
  ['Sat, 07 Mar 2020 10:20:30 GMT', null],
]);

/** A number as a feature's property gives it: a year up to 9999, else milliseconds since 1970 */
const yearOrMillis = (value: number): number => (Math.abs(value) <= 9999 ? Date.UTC(value, 0, 1) : value);

/** A text as a feature's property gives it: a whole year up to 9999, else what `Date.parse` reads */
const yearOrParsed = (value: string): number => {
  const year = Number(value);

  return value.trim() !== '' && Number.isInteger(year) && Math.abs(year) <= 9999
    ? Date.UTC(year, 0, 1)
    : Date.parse(value);
};

write('dates.json', {
  generator:
    "scripts/test/time-fixture.ts: Bun's `Date.parse` in UTC, so that a date and time without a zone (read by `Date.parse` in the page's zone) reads in UTC (a number up to 9999 and a text of a whole year are a year, `Date.UTC(year, 0, 1)`; another number is milliseconds since 1970), null where it reads nothing; `isard`: what isard reads where it differs",
  dates: VALUES.map((value) => {
    const parsed = typeof value === 'number' ? yearOrMillis(value) : yearOrParsed(value);
    const millis = Number.isNaN(parsed) ? null : parsed;

    const otherwise = READ_OTHERWISE.get(value);

    return otherwise === undefined ? { value, millis } : { value, millis, isard: otherwise };
  }),
});
