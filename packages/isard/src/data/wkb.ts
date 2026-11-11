/**
 * Well-Known Binary geometries into GeoJSON (#267: a GeoPackage's features): points, lines, polygons, their multis and
 * collections, either byte order, with Z, M or both (ISO codes 1001…3007, or the extended flags of PostGIS and EWKB;
 * an SRID read past); Z kept as the third coordinate, M left out. Also GeoPackage's binary header before them.
 */

import type { Geometry, Position } from '../layers/features.ts';

/** A reader of the bytes of one geometry and those nested in it */
class Reader {
  private at = 0;
  private little = true;
  private readonly view: DataView;

  constructor(bytes: Uint8Array, from = 0) {
    this.view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
    this.at = from;
  }

  private u32(): number {
    const v = this.view.getUint32(this.at, this.little);

    this.at += 4;

    return v;
  }

  private f64(): number {
    const v = this.view.getFloat64(this.at, this.little);

    this.at += 8;

    return v;
  }

  /** A point's numbers: x, y, and z when it has one; m read past */
  private position(z: boolean, m: boolean): Position {
    const x = this.f64();
    const y = this.f64();
    const height = z ? this.f64() : undefined;

    if (m) this.f64();

    return height === undefined || Number.isNaN(height) ? [x, y] : [x, y, height];
  }

  private positions(z: boolean, m: boolean): Position[] {
    return Array.from({ length: this.u32() }, () => this.position(z, m));
  }

  private rings(z: boolean, m: boolean): Position[][] {
    return Array.from({ length: this.u32() }, () => this.positions(z, m));
  }

  /** The next geometry */
  geometry(): Geometry {
    this.little = this.view.getUint8(this.at) === 1;
    this.at += 1;

    const raw = this.u32();
    // Extended (EWKB): flags in the high bits, an SRID after the type
    const ewkbZ = (raw & 0x80000000) !== 0;
    const ewkbM = (raw & 0x40000000) !== 0;

    if (raw & 0x20000000) this.u32();

    const code = raw & 0x0fffffff;
    const kind = code % 1000;
    const dims = Math.floor(code / 1000);
    const z = ewkbZ || dims === 1 || dims === 3;
    const m = ewkbM || dims === 2 || dims === 3;
    const parts = () => Array.from({ length: this.u32() }, () => this.geometry());

    switch (kind) {
      case 1:
        return { type: 'Point', coordinates: this.position(z, m) };
      case 2:
        return { type: 'LineString', coordinates: this.positions(z, m) };
      case 3:
        return { type: 'Polygon', coordinates: this.rings(z, m) };
      case 4:
        return {
          type: 'MultiPoint',
          coordinates: parts().flatMap((g) => (g.type === 'Point' ? [g.coordinates] : [])),
        };
      case 5:
        return {
          type: 'MultiLineString',
          coordinates: parts().flatMap((g) => (g.type === 'LineString' ? [g.coordinates] : [])),
        };
      case 6:
        return {
          type: 'MultiPolygon',
          coordinates: parts().flatMap((g) => (g.type === 'Polygon' ? [g.coordinates] : [])),
        };
      case 7:
        return { type: 'GeometryCollection', geometries: parts() };
      default:
        throw new Error(`isard: a WKB geometry of type ${code}`);
    }
  }
}

/** A Well-Known Binary geometry (from `from`) into GeoJSON; throws on bytes that are not one */
export const parseWkb = (bytes: Uint8Array, from = 0): Geometry => new Reader(bytes, from).geometry();

/** Bytes of a GeoPackage geometry's envelope, by its indicator (flags bits 1 to 3) */
const ENVELOPES = [0, 32, 48, 48, 64];

/**
 * A GeoPackage geometry blob (its `GP` header: version, flags, SRS id, envelope; then WKB) into GeoJSON; null for an
 * empty geometry or bytes that are not one
 */
export const parseGeoPackageGeometry = (blob: Uint8Array): Geometry | null => {
  if (blob[0] !== 0x47 || blob[1] !== 0x50) return null;

  const flags = blob[3] ?? 0;
  const envelope = ENVELOPES[(flags >> 1) & 7];

  if (envelope === undefined || flags & 0x10) return null;

  try {
    return parseWkb(blob, 8 + envelope);
  } catch {
    return null;
  }
};
