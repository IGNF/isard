/**
 * Mapbox Vector Tiles (MVT 2.1) written: a tile made from others (a source in another grid, `cartography/regrid.ts`)
 * becomes bytes again, read like any tile by isard's one reader and styled by the vector tiles module, which reads
 * tiles as bytes. The protobuf fields one by one, for the tests too.
 */

import type { TileFeature, Value } from './mvt.ts';

/** A varint; a bigint for 64-bit values (negative ones in two's complement, 10 bytes) */
export const varint = (value: number | bigint): number[] => {
  let v = BigInt.asUintN(64, BigInt(value));
  const out: number[] = [];

  do {
    const b = Number(v & 0x7fn);

    v >>= 7n;
    out.push(v > 0n ? b | 0x80 : b);
  } while (v > 0n);

  return out;
};
export const zigzag = (n: number) => (n < 0 ? -2 * n - 1 : 2 * n);
export const tag = (field: number, wire: number) => varint((field << 3) | wire);
/** Pushes `from` onto `to`, one by one: a layer's bytes are too many for a spread's arguments */
const append = (to: number[], from: readonly number[]): number[] => {
  for (const b of from) to.push(b);

  return to;
};
export const bytes = (field: number, data: number[]) => append([...tag(field, 2), ...varint(data.length)], data);
export const string = (field: number, s: string) => bytes(field, [...new TextEncoder().encode(s)]);
export const uint = (field: number, v: number | bigint) => [...tag(field, 0), ...varint(v)];
export const double = (field: number, v: number) => {
  const b = new Uint8Array(8);

  new DataView(b.buffer).setFloat64(0, v, true);

  return [...tag(field, 1), ...b];
};
export const command = (id: number, count: number) => varint((count << 3) | id);

export const tile = (layer: number[]): Uint8Array => {
  return Uint8Array.from(bytes(3, layer));
};

/** A value's message: a string, a double, a boolean */
const valueMessage = (v: Value): number[] => {
  if (typeof v === 'string') return string(1, v);

  return typeof v === 'number' ? double(3, v) : uint(7, v ? 1 : 0);
};

/** A feature's geometry as commands, from the cursor (0, 0): a point list per `MoveTo`, a line's `LineTo`, a ring
 * closed by `ClosePath` (its first point again at its end left out) */
const geometryCommands = (type: number, lists: readonly ArrayLike<number>[]): number[] => {
  let [x, y] = [0, 0];
  const out: number[] = [];
  const to = (px: number, py: number) => {
    append(out, varint(zigzag(px - x)));
    append(out, varint(zigzag(py - y)));
    [x, y] = [px, py];
  };

  lists.forEach((list) => {
    const closed =
      type === 3 && list.length >= 4 && list[0] === list[list.length - 2] && list[1] === list[list.length - 1];
    const n = list.length / 2 - (closed ? 1 : 0);

    if (n < 1 || (type === 3 && n < 3)) return;
    append(out, command(1, type === 1 ? n : 1));
    to(list[0] ?? 0, list[1] ?? 0);
    if (type === 1) {
      for (let i = 1; i < n; i += 1) to(list[i * 2] ?? 0, list[i * 2 + 1] ?? 0);

      return;
    }
    if (n > 1) append(out, command(2, n - 1));
    for (let i = 1; i < n; i += 1) to(list[i * 2] ?? 0, list[i * 2 + 1] ?? 0);
    if (type === 3) append(out, command(7, 1));
  });

  return out;
};

/** A tile's bytes, its layers by name (features of no geometry type left out) */
export const encodeTile = (layers: ReadonlyMap<string, { extent: number; features: readonly TileFeature[] }>) => {
  const out: number[] = [];

  layers.forEach(({ extent, features }, name) => {
    const keys = new Map<string, number>();
    const values = new Map<Value, number>();
    const index = <T>(map: Map<T, number>, key: T) => map.get(key) ?? map.set(key, map.size).size - 1;
    const encoded = features
      .filter((f) => f.type !== 0)
      .map((f) => {
        const tags = Object.entries(f.properties).flatMap(([k, v]) => [index(keys, k), index(values, v)]);

        const feature = uint(3, f.type);

        append(
          feature,
          bytes(
            2,
            tags.flatMap((t) => varint(t)),
          ),
        );

        return append(feature, bytes(4, geometryCommands(f.type, f.geometry)));
      });
    const layer = [...uint(15, 2), ...string(1, name)];

    encoded.forEach((f) => {
      append(layer, bytes(2, f));
    });
    keys.forEach((_, k) => {
      append(layer, string(3, k));
    });
    values.forEach((_, v) => {
      append(layer, bytes(4, valueMessage(v)));
    });
    append(layer, uint(5, extent));
    append(out, bytes(3, layer));
  });

  return Uint8Array.from(out);
};
