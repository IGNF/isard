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
  /** Its properties (a decoded tile's: an object made from its layer's keys and values when read, kept for the task) */
  readonly properties: Record<string, Value>;
  /** Point lists (a decoded tile's: views made as they are read, of one buffer for its whole layer) */
  readonly geometry: readonly Ring[];
}

/**
 * A layer's features in buffers: their coordinates one feature's after the other and where each point list starts and
 * ends; their tags one feature's after the other (a key's index then a value's) and the keys and values they index;
 * per feature, where its point lists and its tags start and end
 */
interface Store {
  values: Int32Array;
  ranges: Uint32Array;
  tags: Uint16Array | Uint32Array;
  keys: string[];
  properties: Value[];
  /** Per feature: its first point list and their end (in `ranges`), its first tag and their end (in `tags`) */
  spans: Uint32Array;
  /** The properties' objects made in the current task, per feature: the layers of a style read a feature's again and
   * again, the tile kept only as buffers between tasks */
  made?: Record<string, Value>[] | undefined;
}

/**
 * A decoded feature: its index in its layer's `Store`, its point lists' views made each time they are read, its
 * properties' object once a task. A city's tile holds some hundred thousand points in thirty thousand lists and a hundred thousand
 * properties: as arrays and objects, which a worker's full collections go through again and again, some 15 MB of its
 * heap a tile; in buffers, under 3 MB
 */
class Feature implements TileFeature {
  constructor(
    readonly type: 1 | 2 | 3,
    private readonly store: Store,
    private readonly index: number,
  ) {}

  get geometry(): Int32Array[] {
    const { values, ranges, spans } = this.store;
    const rings: Int32Array[] = [];
    const end = spans[this.index * 4 + 1] ?? 0;

    for (let r = spans[this.index * 4] ?? 0; r < end; r += 2) rings.push(values.subarray(ranges[r], ranges[r + 1]));

    return rings;
  }

  get properties(): Record<string, Value> {
    const { store } = this;

    if (!store.made) {
      store.made = [];
      setTimeout(() => {
        store.made = undefined;
      });
    }

    const made = store.made[this.index] ?? this.made();

    store.made[this.index] = made;

    return made;
  }

  private made(): Record<string, Value> {
    const { tags, keys, properties, spans } = this.store;
    const out: Record<string, Value> = {};
    const end = spans[this.index * 4 + 3] ?? 0;

    // The tags were checked against the keys and values as they were decoded
    for (let t = spans[this.index * 4 + 2] ?? 0; t < end; t += 2) {
      out[keys[tags[t] ?? 0] ?? ''] = properties[tags[t + 1] ?? 0] ?? '';
    }

    return out;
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
  shapes(): Pick<Store, 'values' | 'ranges'> {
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

/** The heap a decoded tile takes, about (bytes): its features, their tags and coordinates, its keys and values
 * (measured on a city's tile in Bun's JavaScriptCore, Safari's engine) */
export const decodedBytes = (tile: Map<string, TileLayer>): number =>
  [...tile.values()].reduce((sum, layer) => sum + layer.bytes, 0);
/** A feature, about (bytes) */
const FEATURE_BYTES = 70;
/** A key or a value (a string's characters counted apart), about (bytes) */
const VALUE_BYTES = 40;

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

    const types: (1 | 2 | 3)[] = [];
    const spans: number[] = [];
    const coordinates = new Coordinates();
    const tags: number[] = [];

    for (const f of raw) {
      let type: 1 | 2 | 3 = 1;
      const first = coordinates.ranges.length;
      const tagsFirst = tags.length;

      while (f.more) {
        const t = f.varint();

        switch (t >> 3) {
          case 2: {
            const pairs = f.sub();

            while (pairs.more) {
              const k = pairs.varint();
              const v = pairs.varint();

              if (k < keys.length && v < values.length) tags.push(k, v);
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
      types.push(type);
      spans.push(first, coordinates.ranges.length, tagsFirst, tags.length);
    }

    const store: Store = {
      ...coordinates.shapes(),
      tags: Math.max(keys.length, values.length) <= 0x10000 ? Uint16Array.from(tags) : Uint32Array.from(tags),
      keys,
      properties: values,
      spans: Uint32Array.from(spans),
    };
    const features = types.map((type, i) => new Feature(type, store, i));
    const strings = [...keys, ...values].reduce(
      (n: number, v) => n + VALUE_BYTES + (typeof v === 'string' ? v.length : 0),
      0,
    );
    const bytes =
      features.length * FEATURE_BYTES +
      store.values.byteLength +
      store.ranges.byteLength +
      store.tags.byteLength +
      store.spans.byteLength +
      strings;

    layers.set(name, { extent, features, bytes });
  }

  return layers;
};
