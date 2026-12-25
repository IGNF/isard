/**
 * The things placed in a vector tile (trees, street lamps, street furniture) for a layer of placed things' task (the
 * engine's `isard_layers::city::placed::layer`): one call of the vector tiles module (`runPlacingTask`), which
 * downloads the tile or finds it among those this worker keeps, reads its layers once for every task of the layer and
 * places the things, the same each time the tile is cut. This file keeps what each layer's tasks share: the style
 * layers things are placed on and their source's tile URL, compiled by the module.
 */

import type { Answer, Running } from '../../decoding/task-modules.ts';
import type { TaskAsked } from '../../decoding/tasks.ts';
import { type ReadTile, vectorTilesModule, withModule } from '../../decoding/vector-tiles-module.ts';
import { isRecord } from '../../util/guards.ts';
import { PlacingStyle, runPlacingTask } from '../../wasm/isard_vector_tiles.js';

/** What a layer's tasks share, by the layer's key: its source's tile URL and its style layers (their JSON array), and
 * compiled by the module for the instance it belongs to (made again after a trap) */
const styles = new Map<
  number,
  { tiles: string; layers: string; compiled?: { value: PlacingStyle; instance: number } }
>();

/** What the tasks of the layer of key `key` share from now on (`state`: the JSON `{ tiles, layers }` in UTF-8); null:
 * the layer is gone, its style freed */
export const setPlacingStyle = (key: number | undefined, state: Uint8Array | null): void => {
  if (key === undefined) return;

  const compiled = styles.get(key)?.compiled;

  if (compiled?.instance === vectorTilesModule.instance) compiled.value.free();
  styles.delete(key);
  if (!state) return;

  const shared: unknown = JSON.parse(new TextDecoder().decode(state));

  if (!isRecord(shared) || typeof shared.tiles !== 'string')
    throw new Error(`isard: placing style ${key} is unreadable`);
  styles.set(key, { tiles: shared.tiles, layers: JSON.stringify(shared.layers ?? []) });
};

/** The style of key `key` compiled: once, and again after a trap of the module */
const placingStyle = (key: number): PlacingStyle => {
  const style = styles.get(key);

  if (!style) throw new Error(`isard: no placing style ${key}`);
  if (style.compiled?.instance === vectorTilesModule.instance) return style.compiled.value;

  const value = new PlacingStyle(style.layers, style.tiles);

  style.compiled = { value, instance: vectorTilesModule.instance };

  return value;
};

/** What task `asked` places in its tile, as the engine takes it (nothing where the source has no tile); cancelled
 * with `signal`. `otherTile`: the reader of the tiles the module does not download (cartography's) */
export const runPlace = async (
  asked: Extract<TaskAsked, { task: 'place' }>,
  { signal }: Running,
  otherTile: ReadTile,
): Promise<Answer> => {
  const words = await withModule('on a tile', () =>
    runPlacingTask(placingStyle(asked.key), asked.input, asked.priority, signal, otherTile),
  );

  return [{ task: 'place', words }, [words.buffer]];
};
