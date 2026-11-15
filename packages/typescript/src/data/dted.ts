/**
 * DTED (Digital Terrain Elevation Data, MIL-PRF-89020), levels 0 to 2: a cell of a degree, its header (UHL: its origin,
 * its posts' intervals and counts), then a record per meridian from west to east, each post from south to north, a
 * big-endian signed-magnitude 16-bit height in metres above the geoid (EGM96), -32767 where it has none. Read whole:
 * a cell is some 3 MB at level 1 (3″), 25 MB at level 2 (1″).
 */

/** A cell read: its south-west corner, its posts' spacing (degrees), their counts, their heights */
export interface DtedCell {
  west: number;
  south: number;
  /** Degrees between meridians, between parallels */
  lonInterval: number;
  latInterval: number;
  /** Meridians (columns, west to east) and posts on each (south to north) */
  columns: number;
  rows: number;
  /** Metres, `heights[column * rows + row]`, NaN where the cell has none */
  heights: Float32Array;
}

/** The bytes before the first record: UHL, DSI and ACC */
const HEADER = 80 + 648 + 2700;
/** A record's bytes before and after its posts: its sentinel and counts, its checksum */
const RECORD_HEAD = 8;
const RECORD_TAIL = 4;
/** The sentinel opening each record */
const SENTINEL = 0xaa;
/** No height (signed magnitude: -32767) */
const VOID = 0xffff;

/** A 16-bit signed magnitude: its high bit the sign */
const signedMagnitude = (raw: number) => (raw & 0x8000 ? -(raw & 0x7fff) : raw);

const text = (bytes: Uint8Array, from: number, length: number) =>
  String.fromCharCode(...bytes.subarray(from, from + length));

/** Degrees of a `DDDMMSSH` field: south and west negative */
const degrees = (field: string): number => {
  const [d, m, s] = [Number(field.slice(0, 3)), Number(field.slice(3, 5)), Number(field.slice(5, 7))];
  const sign = /[SW]/i.test(field[7] ?? '') ? -1 : 1;

  return sign * (d + m / 60 + s / 3600);
};

/** Reads a DTED cell; throws on bytes that are not one */
export const parseDted = (buffer: ArrayBuffer): DtedCell => {
  const bytes = new Uint8Array(buffer);

  if (text(bytes, 0, 3) !== 'UHL') throw new Error('isard: not a DTED file (no UHL record)');

  const west = degrees(text(bytes, 4, 8));
  const south = degrees(text(bytes, 12, 8));
  // Tenths of a second
  const lonInterval = Number(text(bytes, 20, 4)) / 36_000;
  const latInterval = Number(text(bytes, 24, 4)) / 36_000;
  const columns = Number(text(bytes, 47, 4));
  const rows = Number(text(bytes, 51, 4));

  if (![west, south, lonInterval, latInterval, columns, rows].every(Number.isFinite) || columns < 2 || rows < 2) {
    throw new Error('isard: a DTED header without its grid');
  }

  const record = RECORD_HEAD + 2 * rows + RECORD_TAIL;

  if (bytes.length < HEADER + columns * record) throw new Error('isard: a DTED file cut short');

  const view = new DataView(buffer);
  const heights = new Float32Array(columns * rows);

  for (let c = 0; c < columns; c += 1) {
    const start = HEADER + c * record;

    if (bytes[start] !== SENTINEL) throw new Error(`isard: DTED record ${c} without its sentinel`);
    for (let r = 0; r < rows; r += 1) {
      const raw = view.getUint16(start + RECORD_HEAD + 2 * r);

      heights[c * rows + r] = raw === VOID ? Number.NaN : signedMagnitude(raw);
    }
  }

  return { west, south, lonInterval, latInterval, columns, rows, heights };
};

/** A cell's height at a point, bilinear between its posts; NaN off the cell or where a post has none */
export const dtedHeight = (cell: DtedCell, lon: number, lat: number): number => {
  const x = (lon - cell.west) / cell.lonInterval;
  const y = (lat - cell.south) / cell.latInterval;

  if (!(x >= 0 && y >= 0 && x <= cell.columns - 1 && y <= cell.rows - 1)) return Number.NaN;

  const c = Math.min(Math.floor(x), cell.columns - 2);
  const r = Math.min(Math.floor(y), cell.rows - 2);
  const [tx, ty] = [x - c, y - r];
  const at = (i: number, j: number) => cell.heights[(c + i) * cell.rows + r + j] ?? Number.NaN;

  return (at(0, 0) * (1 - tx) + at(1, 0) * tx) * (1 - ty) + (at(0, 1) * (1 - tx) + at(1, 1) * tx) * ty;
};
