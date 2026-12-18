/**
 * The protobuf fields of a Mapbox Vector Tile (MVT 2.1) written one by one: tiles made by hand for the reader's tests
 * and for its fixture (`scripts/test/mvt-fixture.ts`). isard itself writes tiles in Rust
 * (`isard_layers::vector_tiles::mvt_writer`).
 */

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
