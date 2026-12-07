/** glTF binaries made by the page (the basemap's trees and furniture, the photos): their bounds, their chunks */

/** Lowest and highest of interleaved x, y, z (glTF needs them on positions) */
export const bounds = (xyz: readonly number[]): { min: number[]; max: number[] } => {
  const axes = [0, 1, 2].map((a) => xyz.filter((_, i) => i % 3 === a));

  return { min: axes.map((v) => Math.min(...v)), max: axes.map((v) => Math.max(...v)) };
};

/** A glTF binary of its JSON and its buffer, the chunks padded to 4 bytes (the JSON with spaces, the buffer with
 * zeros) */
export const glbOf = (gltf: unknown, bin: Uint8Array): Uint8Array<ArrayBuffer> => {
  const json = new TextEncoder().encode(JSON.stringify(gltf));
  const jsonLength = Math.ceil(json.length / 4) * 4;
  const binLength = Math.ceil(bin.byteLength / 4) * 4;
  const out = new Uint8Array(12 + 8 + jsonLength + 8 + binLength);
  const view = new DataView(out.buffer);

  view.setUint32(0, 0x46546c67, true);
  view.setUint32(4, 2, true);
  view.setUint32(8, out.length, true);
  view.setUint32(12, jsonLength, true);
  view.setUint32(16, 0x4e4f534a, true);
  out.fill(0x20, 20, 20 + jsonLength);
  out.set(json, 20);
  view.setUint32(20 + jsonLength, binLength, true);
  view.setUint32(24 + jsonLength, 0x004e4942, true);
  out.set(bin, 28 + jsonLength);

  return out;
};
