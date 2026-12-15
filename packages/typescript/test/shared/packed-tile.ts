/**
 * A packed vector tile (`TileVectors.packed`, `isard_layers::vector_tiles::packed`) read back into its arrays by name,
 * for the tests to look inside what a worker hands to the engine. The engine reads it with `Packed::read`; this reader
 * follows the same layout and order (a word of flags, prisms 1, source given 2 and styles alone 4, the `ARRAYS` arrays'
 * byte lengths, then the arrays, each a whole number of 8-byte words) and breaks with it if the layout changes.
 */

/** The tile's arrays as the former worker answer named them */
export interface Unpacked {
  styles: Float32Array;
  features: Uint32Array;
  sublayer: Uint16Array;
  layerNames: string[];
  fills: {
    points: Float64Array;
    ringStart: Uint32Array;
    polygonStart: Uint32Array;
    feature: Uint32Array;
    fillStart: Uint32Array;
  };
  circles: { points: Float64Array; feature: Uint32Array; circleStart: Uint32Array };
  mesh: {
    vertices: Uint8Array;
    indices: Uint32Array;
    fillRanges: Uint32Array;
    prism: boolean;
    pieces: Uint8Array;
    lineTable: Float32Array;
    lineRanges: Uint32Array;
    blocks: Uint8Array;
    blockIndices: Uint32Array;
    blockRanges: Uint32Array;
    bounds: Float64Array;
  };
}

/** How many arrays a packed tile holds (`ARRAYS` in `packed.rs`) */
const ARRAYS = 31;

export const unpacked = (packed: BigUint64Array): Unpacked => {
  const bytes = new Uint8Array(packed.buffer, packed.byteOffset, packed.byteLength);
  let index = 1;
  let at = (ARRAYS + 1) * 8;
  /** The next array, copied out (its start in the buffer aligned for its numbers, the copy's too) */
  const next = <T>(make: (buffer: ArrayBuffer) => T): T => {
    const length = Number(packed[index]);
    const array = make(bytes.slice(at, at + length).buffer);

    index += 1;
    at += Math.ceil(length / 8) * 8;

    return array;
  };
  const styles = next((b) => new Float32Array(b));
  const features = next((b) => new Uint32Array(b));
  const sublayer = next((b) => new Uint16Array(b));
  const fills = {
    points: next((b) => new Float64Array(b)),
    ringStart: next((b) => new Uint32Array(b)),
    polygonStart: next((b) => new Uint32Array(b)),
    feature: next((b) => new Uint32Array(b)),
    fillStart: next((b) => new Uint32Array(b)),
  };
  const circles = {
    points: next((b) => new Float64Array(b)),
    feature: next((b) => new Uint32Array(b)),
    circleStart: next((b) => new Uint32Array(b)),
  };
  const mesh = {
    vertices: next((b) => new Uint8Array(b)),
    indices: next((b) => new Uint32Array(b)),
    fillRanges: next((b) => new Uint32Array(b)),
    prism: ((packed[0] ?? 0n) & 1n) !== 0n,
    pieces: next((b) => new Uint8Array(b)),
    lineTable: next((b) => new Float32Array(b)),
    lineRanges: next((b) => new Uint32Array(b)),
    blocks: next((b) => new Uint8Array(b)),
    blockIndices: next((b) => new Uint32Array(b)),
    blockRanges: next((b) => new Uint32Array(b)),
    bounds: next((b) => new Float64Array(b)),
  };
  const names = next((b) => new Uint8Array(b));
  const decoder = new TextDecoder();
  let start = 0;
  const layerNames = Array.from(
    next((b) => new Uint32Array(b)),
    (length) => {
      const name = decoder.decode(names.subarray(start, start + length));

      start += length;

      return name;
    },
  );

  return { styles, features, sublayer, layerNames, fills, circles, mesh };
};
