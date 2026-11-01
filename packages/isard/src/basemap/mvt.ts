/**
 * Mapbox Vector Tiles (MVT 2.1) decoding: layers of features with their properties and geometry, in tile units
 * (`extent`, usually 4096 across). Points are lists of points, lines lists of lines, polygons lists of rings (the
 * outer ones clockwise in tile coordinates, y down, holes the other way round, as the specification says).
 */

export type Value = string | number | boolean;

/** A point list: x0, y0, x1, y1… in tile units */
export type Ring = ArrayLike<number>;

export interface TileFeature {
  /** 1 point, 2 line, 3 polygon */
  readonly type: 1 | 2 | 3;
  readonly properties: Record<string, Value>;
  /** Point lists (a decoded tile's: views made as they are read, of one buffer for its whole layer) */
  readonly geometry: readonly Ring[];
}

/** A layer's coordinates, one feature's after the other, and where each point list starts and ends */
interface Shapes {
  values: Int32Array;
  ranges: Uint32Array;
}

/**
 * A decoded feature: its point lists as two indices into its layer's `Shapes`, their views made each time they are
 * read. A city's tile holds some hundred thousand points in thirty thousand lists: as arrays (or views kept), some 6 to
 * 9 MB of a worker's heap a tile, which its full collections go through again and again; in one buffer, under 1 MB
 */
class Feature implements TileFeature {
  constructor(
    readonly type: 1 | 2 | 3,
    readonly properties: Record<string, Value>,
    private readonly shapes: Shapes,
    private readonly first: number,
    private readonly end: number,
  ) {}

  get geometry(): Int32Array[] {
    const { values, ranges } = this.shapes;
    const rings: Int32Array[] = [];

    for (let r = this.first; r < this.end; r += 2) rings.push(values.subarray(ranges[r], ranges[r + 1]));

    return rings;
  }
}

export interface TileLayer {
  extent: number;
  features: TileFeature[];
  /** The heap it takes, about (`decodedBytes`) */
  bytes: number;
}

/** Protobuf reader of a buffer range */
class Pbf {
  pos: number;
  constructor(
    private readonly buf: Uint8Array,
    start = 0,
    readonly end = buf.length,
  ) {
    this.pos = start;
  }
  /** An unsigned varint, approximated beyond 2^53; all its bytes are read (up to 10), so the next field is right */
  varint(): number {
    let value = 0;

    for (let shift = 0; shift < 70; shift += 7) {
      const b = this.buf[this.pos++] ?? 0;

      value += (b & 0x7f) * 2 ** shift;
      if (b < 0x80) break;
    }

    return value;
  }
  /** A signed 64-bit varint (two's complement: a negative value takes 10 bytes) */
  int64(): number {
    let lo = 0;
    let hi = 0;

    for (let i = 0; i < 10; i += 1) {
      const b = this.buf[this.pos++] ?? 0;
      const bits = b & 0x7f;

      // Bits 0-27 in the low word, bits 28-31 split, the rest in the high word
      if (i < 4) lo |= bits << (7 * i);
      else if (i === 4) {
        lo |= (bits & 0x0f) << 28;
        hi |= bits >> 4;
      } else hi |= bits << (7 * i - 32);
      if (b < 0x80) break;
    }

    // The high word signed: values from 2^63 up are negative
    return (hi | 0) * 2 ** 32 + (lo >>> 0);
  }
  sint(): number {
    const v = this.varint();

    return v % 2 === 1 ? -(v + 1) / 2 : v / 2;
  }
  /** A length-delimited field as a sub-reader */
  sub(): Pbf {
    const n = this.varint();
    // A length past the end (a truncated tile) stops at the end
    const end = Math.min(this.pos + n, this.end);
    const r = new Pbf(this.buf, this.pos, end);

    this.pos = end;

    return r;
  }
  string(): string {
    const n = this.varint();
    const end = Math.min(this.pos + n, this.end);
    const s = decoder.decode(this.buf.subarray(this.pos, end));

    this.pos = end;

    return s;
  }
  float(): number {
    const v = this.pos + 4 <= this.end ? this.view().getFloat32(this.pos, true) : 0;

    this.pos += 4;

    return v;
  }
  double(): number {
    const v = this.pos + 8 <= this.end ? this.view().getFloat64(this.pos, true) : 0;

    this.pos += 8;

    return v;
  }
  private view(): DataView {
    return new DataView(this.buf.buffer, this.buf.byteOffset, this.buf.byteLength);
  }
  skip(wire: number): void {
    if (wire === 0) this.varint();
    else if (wire === 1) this.pos += 8;
    else if (wire === 2) this.pos += this.varint();
    else if (wire === 5) this.pos += 4;
  }
  get more(): boolean {
    return this.pos < this.end;
  }
}

const decoder = new TextDecoder();

const value = (p: Pbf): Value => {
  let v: Value = '';

  while (p.more) {
    const tag = p.varint();

    switch (tag >> 3) {
      case 1:
        v = p.string();
        break;
      case 2:
        v = p.float();
        break;
      case 3:
        v = p.double();
        break;
      case 4:
        v = p.int64();
        break;
      case 5:
        v = p.varint();
        break;
      case 6:
        v = p.sint();
        break;
      case 7:
        v = p.varint() !== 0;
        break;
      default:
        p.skip(tag & 7);
    }
  }

  return v;
};

/** The coordinates of a layer's features, one after the other, and where each point list starts and ends */
class Coordinates {
  values = new Int32Array(1024);
  length = 0;
  /** Per point list: its first value and its end */
  readonly ranges: number[] = [];

  push(x: number, y: number): void {
    if (this.length + 2 > this.values.length) {
      const grown = new Int32Array(this.values.length * 2);

      grown.set(this.values);
      this.values = grown;
    }
    this.values[this.length++] = x;
    this.values[this.length++] = y;
  }

  /** The values and ranges cut to their lengths (once all are pushed) */
  shapes(): Shapes {
    return { values: this.values.slice(0, this.length), ranges: Uint32Array.from(this.ranges) };
  }
}

/** Pushes the point lists of a geometry's commands (MoveTo, LineTo, ClosePath) */
const geometry = (p: Pbf, out: Coordinates): void => {
  let [x, y] = [0, 0];
  // The first value of the current point list (none before a MoveTo)
  let start = -1;
  const close = () => {
    if (start >= 0) out.ranges.push(start, out.length);
  };

  while (p.more) {
    const command = p.varint();
    const id = command & 7;
    const count = command >> 3;

    if (id === 7) {
      // ClosePath: back to the first point
      if (start >= 0 && out.length > start) out.push(out.values[start] ?? 0, out.values[start + 1] ?? 0);
      continue;
    }
    // A count past the end (a truncated geometry) stops there
    for (let i = 0; i < count && p.more; i += 1) {
      x += p.sint();
      y += p.sint();
      if (id === 1) {
        close();
        start = out.length;
      }
      if (start >= 0) out.push(x, y);
    }
  }
  close();
};

/** The heap a decoded tile takes, about (bytes): its features with their properties, their coordinates (measured on a
 * city's tile in Bun's JavaScriptCore, Safari's engine) */
export const decodedBytes = (tile: Map<string, TileLayer>): number =>
  [...tile.values()].reduce((sum, layer) => sum + layer.bytes, 0);
/** A feature and its properties, about (bytes) */
const FEATURE_BYTES = 270;

/** Decodes a tile; only the layers in `wanted` (all if undefined) */
export const decode = (bytes: Uint8Array, wanted?: Set<string>): Map<string, TileLayer> => {
  const layers = new Map<string, TileLayer>();
  const tile = new Pbf(bytes);

  while (tile.more) {
    const tag = tile.varint();

    if (tag >> 3 !== 3) {
      tile.skip(tag & 7);
      continue;
    }

    const l = tile.sub();
    let name = '';
    let extent = 4096;
    const keys: string[] = [];
    const values: Value[] = [];
    const raw: Pbf[] = [];

    while (l.more) {
      const t = l.varint();

      switch (t >> 3) {
        case 1:
          name = l.string();
          break;
        case 2:
          raw.push(l.sub());
          break;
        case 3:
          keys.push(l.string());
          break;
        case 4:
          values.push(value(l.sub()));
          break;
        case 5:
          extent = l.varint();
          break;
        default:
          l.skip(t & 7);
      }
    }
    if (wanted && !wanted.has(name)) continue;

    const decoded: [type: 1 | 2 | 3, properties: Record<string, Value>, first: number, end: number][] = [];
    const coordinates = new Coordinates();

    for (const f of raw) {
      let type: 1 | 2 | 3 = 1;
      const properties: Record<string, Value> = {};
      const first = coordinates.ranges.length;

      while (f.more) {
        const t = f.varint();

        switch (t >> 3) {
          case 2: {
            const tags = f.sub();

            while (tags.more) {
              const k = keys[tags.varint()];
              const v = values[tags.varint()];

              if (k !== undefined && v !== undefined) properties[k] = v;
            }
            break;
          }
          case 3:
            type = Math.min(3, Math.max(1, f.varint())) as 1 | 2 | 3;
            break;
          case 4:
            geometry(f.sub(), coordinates);
            break;
          default:
            f.skip(t & 7);
        }
      }
      decoded.push([type, properties, first, coordinates.ranges.length]);
    }

    const shapes = coordinates.shapes();
    const features = decoded.map(([type, properties, first, end]) => new Feature(type, properties, shapes, first, end));
    const bytes = features.length * FEATURE_BYTES + shapes.values.byteLength + shapes.ranges.byteLength;

    layers.set(name, { extent, features, bytes });
  }

  return layers;
};
