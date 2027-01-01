/**
 * The things placed in a vector tile (trees, street lamps, street furniture) for a layer of placed things' task (the
 * engine's `isard_layers::city::placed::layer`): one call of the vector tiles module (`runPlacingTask`), which
 * downloads the tile or finds it among those this worker keeps, reads its layers once for every task of the layer and
 * places the things, the same each time the tile is cut. This file keeps what each layer's tasks share: the style
 * layers things are placed on and their source's tile URL, compiled by the module.
 */

import { CompiledByLayer } from '../../decoding/compiled-by-layer.ts';
import type { Answer, Running } from '../../decoding/task-modules.ts';
import type { TaskAsked } from '../../decoding/tasks.ts';
import { type ReadTile, withModule } from '../../decoding/vector-tiles-module.ts';
import { PlacingStyle, runPlacingTask } from '../../generated/wasm/isard_vector_tiles.js';
import { isRecord } from '../../util/guards.ts';

/** What each layer's tasks share: its source's tile URL and its style layers (their JSON array), compiled by the
 * module */
const styles = new CompiledByLayer(
  'placing style',
  ({ tiles, layers }: { tiles: string; layers: string }) => new PlacingStyle(layers, tiles),
);

/** What the tasks of the layer of key `key` share from now on (`state`: the JSON `{ tiles, layers }` in UTF-8); null:
 * the layer is gone, its style freed */
export const setPlacingStyle = (key: number | undefined, state: Uint8Array | null): void => {
  if (key === undefined) return;
  styles.set(key, undefined);
  if (!state) return;

  const shared: unknown = JSON.parse(new TextDecoder().decode(state));

  if (!isRecord(shared) || typeof shared.tiles !== 'string')
    throw new Error(`isard: placing style ${key} is unreadable`);
  styles.set(key, { tiles: shared.tiles, layers: JSON.stringify(shared.layers ?? []) });
};

/** What task `asked` places in its tile, as the engine takes it (nothing where the source has no tile); cancelled
 * with `signal`. `otherTile`: the reader of the tiles the module does not download (cartography's) */
export const runPlace = async (
  asked: Extract<TaskAsked, { task: 'place' }>,
  { signal }: Running,
  otherTile: ReadTile,
): Promise<Answer> => {
  const words = await withModule('on a tile', () =>
    runPlacingTask(styles.get(asked.key), asked.input, asked.priority, signal, otherTile),
  );

  return [{ task: 'place', words }, [words.buffer]];
};
