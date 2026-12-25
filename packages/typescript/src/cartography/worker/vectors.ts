/** The task of a vector tile of `vectors()`, as the engine starts it (`isard_layers::vector_tiles::task`): one call of
 * the vector tiles module (`runVectorTileTask`), which downloads the tile's source tile or finds it among those this
 * worker keeps, styles it under the style its layer broadcast, cuts it to the tile, makes it ready for the GPU and
 * packs it into one buffer handed over to the page (or packs its styles alone, the task restyling the tile). This
 * file keeps each layer's style, compiled by the module, and reads for the module the tiles it does not download
 * itself: those of a file and of a source in another grid, from the modules loaded for them */

import type { Answer, Running } from '../../decoding/task-modules.ts';
import type { Priority, TaskAsked } from '../../decoding/tasks.ts';
import { Lru } from '../../util/lru.ts';
import { downloadTile, runVectorTileTask, VectorTileTaskStyle } from '../../wasm/isard_vector_tiles.js';
import { tileBytes as archivedTileBytes } from '../archives.ts';
import { isRegriddedTile, regriddedTile } from '../regrid.ts';
import { vectorTilesModule, withModule } from './module.ts';

/** The style a vector layer's engine broadcast, by the layer's key: its bytes and version, and compiled by the module
 * for the instance it belongs to (made again after a trap) */
const styles = new Map<
  number,
  { version: number; bytes: Uint8Array; compiled?: { value: VectorTileTaskStyle; instance: number } }
>();

/** Operators of the styles' expressions the module does not know, already reported */
const unsupported = new Set<string>();

/** The style of the layer of key `key`, version `version`, from now on (in place of the one before); null: the layer
 * is gone, its style freed */
export const setVectorStyle = (key: number | undefined, version: number, bytes: Uint8Array | null): void => {
  if (key === undefined) return;

  const compiled = styles.get(key)?.compiled;

  if (compiled?.instance === vectorTilesModule.instance) compiled.value.free();
  if (bytes) styles.set(key, { version, bytes });
  else styles.delete(key);
};

/** The style of key `key` compiled by the module: once, and again after a trap of the module; an operator it does not
 * know reported once */
const compiledStyle = (key: number): VectorTileTaskStyle => {
  const style = styles.get(key);

  if (!style) throw new Error(`isard: no vector tile style ${key}`);
  if (style.compiled?.instance === vectorTilesModule.instance) return style.compiled.value;

  const value = new VectorTileTaskStyle(style.version, style.bytes);

  value
    .unsupported()
    .filter((op) => !unsupported.has(op))
    .forEach((op) => {
      unsupported.add(op);
      console.warn(`isard: the style expression "${op}" is not supported`);
    });
  style.compiled = { value, instance: vectorTilesModule.instance };

  return value;
};

/** Source tiles kept for the tiles made of them: a Mercator tile is made of 16 at most (`isard-layers`'
 * `vector_tiles::regrid`), its neighbours of mostly the same ones, so those of the last few tiles made */
const SOURCE_TILES_KEPT = 64;
/** The bytes of the source tiles of sources in another grid, by URL, as downloaded: the regrid module reads them, the
 * vector tiles module keeps only the tiles made of them */
const sourceTiles = new Lru<string, Promise<Uint8Array | undefined>>(SOURCE_TILES_KEPT);

/** The bytes of a source tile of a source in another grid, downloaded once for the tiles made of it; for no task of
 * its own (never aborted): the tasks of several tiles wait on it, through the tiles made */
const sourceTile = (url: string, priority: Priority): Promise<Uint8Array | undefined> => {
  const hit = sourceTiles.get(url);

  if (hit) return hit;

  const pending = withModule(`downloading ${url}`, () => downloadTile(url, priority, new AbortController().signal));

  pending.catch(() => sourceTiles.delete(url));
  sourceTiles.set(url, pending);

  return pending;
};

/** The bytes of a tile the vector tiles module does not download itself (`bindings/vector-tiles`' `source`), undefined
 * where there is none: made by the regrid module from the tiles of a source in another grid (`regrid:`), or read from
 * its file by the archives module (`pmtiles://`, `mbtiles://`) */
export const otherTile = (url: string, priority: Priority, signal: AbortSignal): Promise<Uint8Array | undefined> =>
  isRegriddedTile(url)
    ? regriddedTile(url, (source) => sourceTile(source, priority))
    : archivedTileBytes(url, priority, signal);

/** The tile of task `asked` prepared and packed, with its labels if its style has some and its source tile's bytes if
 * the task asks for them, or its styles alone if the task restyles it; cancelled with `signal` (the module's error
 * then the signal's reason, an `AbortError`) */
export const runVectors = async (
  asked: Extract<TaskAsked, { task: 'vectors' }>,
  { signal }: Running,
): Promise<Answer> => {
  const { key, input, covered = new Float64Array(), priority } = asked;
  const tile = await withModule('on a vector tile', () =>
    runVectorTileTask(compiledStyle(key), input, covered, priority, signal, otherTile),
  );
  const words = tile.packed() as BigUint64Array<ArrayBuffer>;
  const attached = tile.patterns();

  tile.free();

  return [{ task: 'vectors', words, attached }, [words.buffer]];
};
