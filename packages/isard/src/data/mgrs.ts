/**
 * UTM and MGRS (#263): a position written and read as defence and civil security teams give it. UTM: its zone (1 to
 * 60, the 6° strips from 180° W; Norway's 32 V and Svalbard's 31 to 37 X their exceptions), its hemisphere, its
 * easting and northing in metres (the zone's transverse Mercator, `getCrs('EPSG:326zz')`). MGRS: the same with its
 * latitude band (C to X, 8° each, X 12°), its 100 km square (two letters) and its digits within it (1 to 5 each: 10 km
 * to 1 m). Between 80° S and 84° N: the polar caps (UPS) are not written.
 */

import type { LonLat } from '../types.ts';
import { getCrs } from './crs.ts';

/** A position in UTM */
export interface Utm {
  zone: number;
  hemisphere: 'N' | 'S';
  easting: number;
  northing: number;
}

/** The latitude bands, from 80° S, 8° each (X 12°, to 84° N) */
const BANDS = 'CDEFGHJKLMNPQRSTUVWX';
/** The column letters of the 100 km squares, by zone (repeating every three zones) */
const COLUMNS = ['ABCDEFGH', 'JKLMNPQR', 'STUVWXYZ'];
/** The row letters, every 100 km of northing (shifted by five in the even zones) */
const ROWS = 'ABCDEFGHJKLMNPQRSTUV';

/** The UTM zone of a position, Norway's and Svalbard's exceptions included */
export const utmZone = ([lon, lat]: LonLat): number => {
  const zone = Math.floor(((((lon + 180) % 360) + 360) % 360) / 6) + 1;

  if (lat >= 56 && lat < 64 && lon >= 3 && lon < 12) return 32;
  if (lat >= 72 && lat < 84 && lon >= 0 && lon < 42) {
    if (lon < 9) return 31;
    if (lon < 21) return 33;
    if (lon < 33) return 35;

    return 37;
  }

  return Math.min(zone, 60);
};

/** The UTM zone's CRS of a hemisphere (WGS 84) */
const zoneCrs = (zone: number, hemisphere: 'N' | 'S') => getCrs(`EPSG:${(hemisphere === 'N' ? 32600 : 32700) + zone}`);

/** Whether a latitude has UTM and MGRS (80° S to 84° N) */
const covered = (lat: number) => lat >= -80 && lat <= 84;

/** A position in UTM: its zone's, or another `zone`'s (a line drawn across a zone's edge) */
export const toUtm = (lonLat: LonLat, zone = utmZone(lonLat)): Utm => {
  if (!covered(lonLat[1])) throw new Error('isard: UTM covers 80° S to 84° N');

  const hemisphere = lonLat[1] < 0 ? 'S' : 'N';
  const [easting = 0, northing = 0] = zoneCrs(zone, hemisphere).forward(lonLat);

  return { zone, hemisphere, easting, northing };
};

/** A UTM position's longitude and latitude */
export const fromUtm = ({ zone, hemisphere, easting, northing }: Utm): LonLat => {
  const [lon = 0, lat = 0] = zoneCrs(zone, hemisphere).inverse([easting, northing]);

  return [lon, lat];
};

/** The latitude band of a latitude */
export const latitudeBand = (lat: number): string =>
  BANDS[Math.min(19, Math.max(0, Math.floor((lat + 80) / 8)))] ?? 'X';

/** The two letters of the 100 km square of a UTM position */
export const squareId = ({ zone, easting, northing }: Pick<Utm, 'zone' | 'easting' | 'northing'>): string => {
  const column = COLUMNS[(zone - 1) % 3]?.[Math.floor(easting / 100_000) - 1] ?? '?';
  const row = ROWS[(((Math.floor(northing / 100_000) + (zone % 2 === 0 ? 5 : 0)) % 20) + 20) % 20] ?? '?';

  return column + row;
};

/** A position in MGRS: `precision` digits each (5: a metre, the default; 1: 10 km), as `31U DQ 52123 12345` */
export const toMgrs = (lonLat: LonLat, precision = 5): string => {
  const utm = toUtm(lonLat);
  const digits = Math.max(0, Math.min(5, Math.round(precision)));
  const within = (value: number) =>
    digits === 0 ? '' : String(Math.floor((value % 100_000) / 10 ** (5 - digits))).padStart(digits, '0');
  const [e, n] = [within(utm.easting), within(utm.northing)];

  return `${utm.zone}${latitudeBand(lonLat[1])} ${squareId(utm)}${digits ? ` ${e} ${n}` : ''}`;
};

/** What `fromMgrs` reads: the position at the middle of its square of its precision, and that square's size */
export interface MgrsPosition {
  lonLat: LonLat;
  /** Metres a side of the square the text names (1 for ten digits, 100 000 for none) */
  precision: number;
}

/**
 * Reads an MGRS position (`31UDQ5212312345`, `31U DQ 52123 12345`, lower case too): the middle of the square it
 * names. Throws on a text that is none
 */
export const fromMgrs = (text: string): MgrsPosition => {
  const found = /^\s*(\d{1,2})\s*([C-HJ-NP-X])\s*([A-HJ-NP-Z])([A-HJ-NP-V])\s*(\d*)\s*(\d*)\s*$/i.exec(text);

  if (!found) throw new Error(`isard: not an MGRS position: ${text}`);

  const [, zoneText = '', bandText = '', columnText = '', rowText = '', first = '', second = ''] = found;
  const digits = second ? `${first}${second}` : first;

  if (digits.length % 2 !== 0 || digits.length > 10) throw new Error(`isard: MGRS digits come in pairs: ${text}`);

  const zone = Number(zoneText);
  const band = bandText.toUpperCase();
  const half = digits.length / 2;
  const precision = 10 ** (5 - half);
  const offset = (part: string) => (part ? Number(part) * precision : 0);
  const column = (COLUMNS[(zone - 1) % 3] ?? '').indexOf(columnText.toUpperCase());
  const row = ROWS.indexOf(rowText.toUpperCase());

  if (zone < 1 || zone > 60 || column < 0 || row < 0) throw new Error(`isard: not an MGRS position: ${text}`);

  const easting = (column + 1) * 100_000 + offset(digits.slice(0, half)) + precision / 2;
  const rowNorthing =
    ((row - (zone % 2 === 0 ? 5 : 0) + 20) % 20) * 100_000 + offset(digits.slice(half)) + precision / 2;
  // The band's southern edge: the northing it starts at, the rows repeating every 2000 km
  const south = -80 + BANDS.indexOf(band) * 8;
  const hemisphere = south < 0 ? 'S' : 'N';
  const bandNorthing = toUtm([zone * 6 - 183, south], zone).northing;
  const cycle = 2_000_000;
  const northing = rowNorthing + cycle * Math.ceil((bandNorthing - rowNorthing - 100_000) / cycle);

  return { lonLat: fromUtm({ zone, hemisphere, easting, northing }), precision };
};
