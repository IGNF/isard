/** A small protobuf writer, for the tests of what reads Mapbox Vector Tiles */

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
export const bytes = (field: number, data: number[]) => [...tag(field, 2), ...varint(data.length), ...data];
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

/** A tile of one layer of polygons, each a box (tile units, `extent` across) with string properties */
export const boxesTile = (
  name: string,
  boxes: { properties: Record<string, string>; box: [number, number, number, number] }[],
  extent = 4096,
): Uint8Array => {
  const keys = [...new Set(boxes.flatMap((b) => Object.keys(b.properties)))];
  const values = [...new Set(boxes.flatMap((b) => Object.values(b.properties)))];
  const features = boxes.map(({ properties, box: [u0, v0, u1, v1] }) => {
    const tags = Object.entries(properties).flatMap(([k, v]) => [
      ...varint(keys.indexOf(k)),
      ...varint(values.indexOf(v)),
    ]);
    // Clockwise in tile units (y down): the outer ring
    const geometry = [
      ...command(1, 1),
      ...varint(zigzag(u0)),
      ...varint(zigzag(v0)),
      ...command(2, 3),
      ...[u1 - u0, 0, 0, v1 - v0, u0 - u1, 0].flatMap((d) => varint(zigzag(d))),
      ...command(7, 1),
    ];

    return bytes(2, [...bytes(2, tags), ...uint(3, 3), ...bytes(4, geometry)]);
  });

  return tile([
    ...string(1, name),
    ...features.flat(),
    ...keys.flatMap((k) => string(3, k)),
    ...values.flatMap((v) => bytes(4, string(1, v))),
    ...uint(5, extent),
    ...uint(15, 2),
  ]);
};
