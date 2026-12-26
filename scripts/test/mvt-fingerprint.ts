/**
 * What the MVT contract test compares (`tests/fixtures/mvt.json`): per layer its name, extent, counts, the fingerprints
 * of its geometry and properties, and its first small feature in full. Computed the same way from the reference
 * (`@mapbox/vector-tile`, by `scripts/test/mvt-fixture.ts`) and from isard's reader (`mvt.test.ts`); the Rust test
 * (`crates/domain/layers/tests/mvt.rs`) computes them the same way again.
 *
 * - `geometry`: FNV-1a (32 bits) over 32-bit words, little-endian: per feature its kind and number of point lists,
 *   per list its number of points then each point's x and y.
 * - `properties`: FNV-1a over the UTF-8 text, per feature, of its properties sorted by key, `key=value;` each (a value
 *   `s:` and its text, `n:` and the 16 hexadecimal digits of its float64 bits, or `b:true`, `b:false`), then `\n`.
 * - `ids`: FNV-1a over 32-bit words: per feature 0 without an id, else 1 then the id's low and high 32 bits. Only the
 *   readers that give the ids compare it (not the SDK's, which has no use for them yet).
 */

export type Value = string | number | boolean;

/** A feature as both readers give it */
export interface ReadFeature {
  /** 0 unknown, 1 point, 2 line, 3 polygon */
  type: number;
  /** Its id, when the reader gives it */
  id?: number | undefined;
  properties: Record<string, Value>;
  /** Point lists: x0, y0, x1, y1… */
  geometry: readonly ArrayLike<number>[];
}

export interface LayerSummary {
  name: string;
  extent: number;
  features: number;
  /** Features per kind: unknown, point, line, polygon */
  geometryTypes: [number, number, number, number];
  lists: number;
  points: number;
  geometry: string;
  properties: string;
  ids: string;
  /** Its first feature of 32 points at most, in full */
  first?: { type: number; properties: Record<string, Value>; geometry: number[][] };
}

const OFFSET = 0x811c9dc5;
const PRIME = 0x01000193;

/** FNV-1a over bytes, continuing from `hash` */
const fnvBytes = (hash: number, bytes: ArrayLike<number>): number => {
  let h = hash;

  for (let i = 0; i < bytes.length; i += 1) h = Math.imul(h ^ (bytes[i] ?? 0), PRIME) >>> 0;

  return h;
};

/** FNV-1a over a 32-bit word, little-endian */
const fnvWord = (hash: number, word: number): number =>
  fnvBytes(hash, [word & 0xff, (word >>> 8) & 0xff, (word >>> 16) & 0xff, (word >>> 24) & 0xff]);

const hex = (hash: number) => hash.toString(16).padStart(8, '0');

const bits = new DataView(new ArrayBuffer(8));

/** A value as the fingerprint writes it */
const valueText = (value: Value): string => {
  if (typeof value === 'string') return `s:${value}`;
  if (typeof value === 'boolean') return `b:${value}`;
  bits.setFloat64(0, value);

  return `n:${bits.getBigUint64(0).toString(16).padStart(16, '0')}`;
};

const utf8 = new TextEncoder();

/** The summary of a layer read */
export const summary = (name: string, extent: number, features: readonly ReadFeature[]): LayerSummary => {
  const geometryTypes: [number, number, number, number] = [0, 0, 0, 0];
  let [lists, points, geometry, properties, ids] = [0, 0, OFFSET, OFFSET, OFFSET];
  let first: LayerSummary['first'];

  features.forEach((f) => {
    geometryTypes[f.type] = (geometryTypes[f.type] ?? 0) + 1;
    geometry = fnvWord(fnvWord(geometry, f.type), f.geometry.length);
    f.geometry.forEach((list) => {
      geometry = fnvWord(geometry, list.length / 2);
      for (let i = 0; i < list.length; i += 1) geometry = fnvWord(geometry, list[i] ?? 0);
      points += list.length / 2;
    });
    lists += f.geometry.length;
    ids =
      f.id === undefined
        ? fnvWord(ids, 0)
        : fnvWord(fnvWord(fnvWord(ids, 1), f.id % 2 ** 32), Math.floor(f.id / 2 ** 32));

    const text = Object.keys(f.properties)
      .sort()
      .map((key) => `${key}=${valueText(f.properties[key] ?? '')};`)
      .join('');

    properties = fnvBytes(properties, utf8.encode(`${text}\n`));

    const size = f.geometry.reduce((n, list) => n + list.length / 2, 0);

    if (!first && size <= 32) {
      first = { type: f.type, properties: { ...f.properties }, geometry: f.geometry.map((list) => Array.from(list)) };
    }
  });

  return {
    name,
    extent,
    features: features.length,
    geometryTypes,
    lists,
    points,
    geometry: hex(geometry),
    properties: hex(properties),
    ids: hex(ids),
    ...(first ? { first } : {}),
  };
};
