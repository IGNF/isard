/**
 * A vector tile task's input (`BasemapWork` `vectors`' `input`) written and read back as the engine does, for the tests
 * to start a task as the engine would. The engine writes it with `VectorTileTask::to_bytes` and the workers read it with
 * `VectorTileTask::from_bytes` (`crates/domain/layers/src/vector_tiles/task.rs`); this follows the same 14 bytes (the
 * style's version and the tile's key, little-endian, the deepest level, the flags: prisms 1, source given 2, styles alone 4) and breaks
 * with it if the layout changes, as `packed-tile.ts` does for the packed tile.
 */

/** How a task asks for its tile: the deepest level tiles are cut at, the prisms, its source tile given back, its
 * features' styles alone (a restyle) */
export interface TaskFlags {
  deepest?: number;
  prism?: boolean;
  withSource?: boolean;
  restyle?: boolean;
}

/** The input of a task of tile `z/x/y` under the style's version `version` */
export const taskInput = (
  version: number,
  [z, x, y]: readonly number[],
  { deepest = 14, prism = false, withSource = false, restyle = false }: TaskFlags = {},
): Uint8Array<ArrayBuffer> => {
  const input = new Uint8Array(14);
  const view = new DataView(input.buffer);

  view.setUint32(0, version, true);
  view.setBigUint64(4, (BigInt(z ?? 0) << 58n) | (BigInt(x ?? 0) << 29n) | BigInt(y ?? 0), true);
  input[12] = deepest;
  input[13] = (prism ? 1 : 0) | (withSource ? 2 : 0) | (restyle ? 4 : 0);

  return input;
};

/** The tile a task's input names: its level, column and row */
export const inputTile = (input: Uint8Array | undefined): number[] => {
  if (!input) return [];

  const key = new DataView(input.buffer, input.byteOffset, input.byteLength).getBigUint64(4, true);

  return [Number(key >> 58n), Number((key >> 29n) & 0x1fffffffn), Number(key & 0x1fffffffn)];
};
