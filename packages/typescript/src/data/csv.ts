/**
 * CSV to GeoJSON, for the feature layers: points from a longitude and a latitude column, or geometries from a WKT
 * column. `map.addCircles({ data: parseCsv(await (await fetch('stations.csv')).text()) })`.
 */

import type { CrsLike } from '../geodesy/geodesy.api.ts';
import type { Feature, FeatureCollection, Geometry, Position, Properties } from './features.ts';
import { reproject } from './reproject.ts';

export interface CsvOptions {
  /** The column of the longitudes (or x), default the first named lon, lng, long, longitude or x */
  lon?: string;
  /** The column of the latitudes (or y), default the first named lat, latitude or y */
  lat?: string;
  /** A column of WKT geometries (`POINT (2.35 48.85)`, `POLYGON ((…))`), over `lon` and `lat`; default the first named
   * wkt, geometry, geom or the_geom */
  wkt?: string;
  /** The separator, default the one of `,`, `;` and tab the first line has most of */
  delimiter?: string;
  /** The CRS of the coordinates (default longitudes and latitudes) */
  crs?: CrsLike;
}

/** The rows of a CSV text (RFC 4180: quoted fields hold separators, line breaks and doubled quotes) */
const rows = (text: string, delimiter: string): string[][] => {
  const out: string[][] = [];
  let row: string[] = [];
  let field = '';
  let quoted = false;

  for (let i = 0; i < text.length; i += 1) {
    const c = text[i];

    if (quoted) {
      if (c === '"' && text[i + 1] === '"') {
        field += '"';
        i += 1;
      } else if (c === '"') {
        quoted = false;
      } else {
        field += c;
      }
    } else if (c === '"' && field === '') {
      quoted = true;
    } else if (c === delimiter) {
      row.push(field);
      field = '';
    } else if (c === '\n' || c === '\r') {
      if (c === '\r' && text[i + 1] === '\n') i += 1;
      row.push(field);
      out.push(row);
      row = [];
      field = '';
    } else {
      field += c;
    }
  }
  if (field !== '' || row.length > 0) {
    row.push(field);
    out.push(row);
  }

  return out.filter((r) => r.some((f) => f !== ''));
};

/** A value as written, or a number when it reads as one (not a code with leading zeros, such as a commune's) */
const value = (field: string): unknown =>
  /^-?(?:0|[1-9]\d*)(?:\.\d+)?(?:[eE][-+]?\d+)?$/.test(field.trim()) ? Number(field) : field;

/** A coordinate, a decimal comma read as a point (French files separated by semicolons) */
const coordinate = (field: string | undefined): number =>
  field === undefined || field.trim() === '' ? Number.NaN : Number(field.trim().replace(',', '.'));

/** The geometry of a WKT text (2D, 3D, `Z` and `M` tags; `EMPTY`); null for one it does not read */
export const parseWktGeometry = (text: string): Geometry | null => {
  const match = /^\s*(?:SRID=\d+;)?\s*([A-Za-z]+)\s*(?:Z|M|ZM)?\s*(.*)$/s.exec(text);

  if (!match) return null;

  const type = (match[1] ?? '').toUpperCase();
  const body = (match[2] ?? '').trim();

  if (/^EMPTY$/i.test(body)) return null;

  // The nested lists as JSON: `((1 2, 3 4))` to `[[[1,2],[3,4]]]`
  let nested: unknown;

  try {
    nested = JSON.parse(
      body
        .replace(/\(/g, '[')
        .replace(/\)/g, ']')
        .replace(
          /(-?[\d.]+(?:[eE][-+]?\d+)?)(?:\s+(-?[\d.]+(?:[eE][-+]?\d+)?))+/g,
          (m) => `[${m.trim().split(/\s+/).join(',')}]`,
        ),
    );
  } catch {
    return null;
  }

  const position = (p: unknown): Position =>
    Array.isArray(p) ? [Number(p[0]), Number(p[1]), ...p.slice(2, 3).map(Number)] : [Number.NaN, Number.NaN];
  const list = (l: unknown): Position[] =>
    Array.isArray(l) ? l.map((p) => position(Array.isArray(p[0]) ? p[0] : p)) : [];
  const lists = (l: unknown): Position[][] => (Array.isArray(l) ? l.map(list) : []);

  switch (type) {
    case 'POINT':
      return Array.isArray(nested) ? { type: 'Point', coordinates: position(nested[0]) } : null;
    case 'MULTIPOINT':
      return { type: 'MultiPoint', coordinates: list(nested) };
    case 'LINESTRING':
      return { type: 'LineString', coordinates: list(nested) };
    case 'MULTILINESTRING':
    case 'POLYGON':
      return { type: type === 'POLYGON' ? 'Polygon' : 'MultiLineString', coordinates: lists(nested) };
    case 'MULTIPOLYGON':
      return { type: 'MultiPolygon', coordinates: Array.isArray(nested) ? nested.map(lists) : [] };
    default:
      return null;
  }
};

/** The column given, else the first header among `names` (case aside); -1 for none */
const column = (header: string[], names: string[], given: string | undefined): number =>
  given === undefined ? header.findIndex((h) => names.includes(h.trim().toLowerCase())) : header.indexOf(given);

/**
 * The rows of a CSV file as features: a point a row from its longitude and latitude columns, or the geometry of its
 * WKT column; the other columns as properties (numbers where they read as numbers). A row without a position has a
 * null geometry. Reprojected from `crs` when given. Throws when the file has neither coordinates nor WKT
 */
export const parseCsv = <P = Properties>(text: string, options: CsvOptions = {}): FeatureCollection<P> => {
  const firstLine = text.slice(0, text.search(/\r?\n|$/));
  const delimiter =
    options.delimiter ??
    [',', ';', '\t'].reduce((best, d) => (firstLine.split(d).length > firstLine.split(best).length ? d : best), ',');
  const [header = [], ...body] = rows(text.replace(/^﻿/, ''), delimiter);
  const wkt = column(header, ['wkt', 'geometry', 'geom', 'the_geom'], options.wkt);
  const lon = column(header, ['lon', 'lng', 'long', 'longitude', 'x'], options.lon);
  const lat = column(header, ['lat', 'latitude', 'y'], options.lat);

  if (wkt < 0 && (lon < 0 || lat < 0)) {
    throw new Error(
      `isard: no coordinates in the CSV's columns (${header.join(', ')}): name them in { lon, lat } or { wkt }`,
    );
  }

  const geometryOf = (row: string[]): Geometry | null => {
    if (wkt >= 0) return parseWktGeometry(row[wkt] ?? '');

    const position: Position = [coordinate(row[lon]), coordinate(row[lat])];

    return Number.isFinite(position[0]) && Number.isFinite(position[1])
      ? { type: 'Point', coordinates: position }
      : null;
  };
  const features = body.map((row): Feature<P> => {
    const properties: Properties = {};

    header.forEach((name, i) => {
      if (i !== wkt) properties[name] = value(row[i] ?? '');
    });

    return { type: 'Feature', geometry: geometryOf(row), properties: properties as P };
  });

  return reproject(features, options.crs);
};
