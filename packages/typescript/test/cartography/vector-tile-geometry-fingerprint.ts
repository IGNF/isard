/** What the characterization of a vector tile's geometry (`tests/fixtures/vector-tile-geometry.json`) keeps of each
 * array: its length, a hash of its bytes (any bit changed shows) and the sum of its numbers (where a difference is,
 * to read it). The Rust test (`crates/domain/layers/tests/vector_tile_geometry.rs`) computes the same */

export interface Fingerprint {
  length: number;
  /** FNV-1a (32 bits) of its bytes, little-endian, in hexadecimal */
  hash: string;
  /** The sum of its numbers in their order, those that are not numbers (NaN) left out */
  sum: number;
}

type Numbers = Float64Array | Float32Array | Uint32Array | Uint16Array | Uint8Array;

/** FNV-1a (32 bits) of bytes, in hexadecimal */
const fnv1a = (bytes: Uint8Array): string => {
  let hash = 0x811c9dc5;

  for (const byte of bytes) hash = Math.imul(hash ^ byte, 0x01000193) >>> 0;

  return hash.toString(16).padStart(8, '0');
};

export const fingerprint = (array: Numbers): Fingerprint => {
  let sum = 0;

  for (const v of array) if (!Number.isNaN(v)) sum += v;

  return { length: array.length, hash: fnv1a(new Uint8Array(array.buffer, array.byteOffset, array.byteLength)), sum };
};
