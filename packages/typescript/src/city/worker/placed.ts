/**
 * The things placed in a vector tile (trees, street lamps, street furniture) for a layer of placed things' task (the
 * engine's `isard_layers::city::placed::layer`): placed by the vector tiles module (`PlacingTask.place`) from its
 * reading of the tile the worker's cache keeps (`placingReads`: the tile read once for all its jobs), the same each
 * time the tile is cut.
 */

import type { TileLayer } from '../../data/mvt.ts';
import { loadVectorTilesModule, recoverFromTrap, vectorTilesModule } from '../../decoding/basemap/module.ts';
import type { WorkOf } from '../../decoding/basemap/protocol.ts';
import {
  aborted,
  freePlacingRead,
  placingLayers,
  placingReads,
  type Renderer,
  tile,
  tileBytes,
} from '../../decoding/basemap/tiles.ts';
import { tileUrl } from '../../util/geo.ts';
import { PlacingStyle, PlacingTask, readVectorTile, type VectorTile } from '../../wasm/isard_vector_tiles.js';

/** A renderer's style layers compiled by the module, for the instance they belong to (made again after a trap) */
const styles = new WeakMap<Renderer, { value: PlacingStyle; instance: number }>();

/** Renderer `r`'s style layers compiled: once, and again after a trap of the module */
const placingStyle = (r: Renderer): PlacingStyle => {
  const compiled = styles.get(r);

  if (compiled?.instance === vectorTilesModule.instance) return compiled.value;

  const value = new PlacingStyle(JSON.stringify(r.layers));

  styles.set(r, { value, instance: vectorTilesModule.instance });

  return value;
};

/** The source layers of renderer `r`'s style layers */
const sourceLayers = (r: Renderer): string[] => [...new Set(r.layers.flatMap((l) => l['source-layer'] ?? []))];

/** The module's reading of the layers `names` of a decoded tile: the one kept as the tile was read, or, for a tile read
 * before this worker placed things from these layers, read once more from its bytes and kept with it */
const placingRead = (layers: Map<string, TileLayer>, names: readonly string[]): VectorTile | undefined => {
  const kept = placingReads.get(layers);

  if (kept?.instance === vectorTilesModule.instance && names.every((n) => kept.names.includes(n))) return kept.read;

  const bytes = tileBytes.get(layers);

  if (!bytes) return undefined;

  const all = [...placingLayers];
  const read = readVectorTile(bytes);

  freePlacingRead(layers);
  read.keepLayers(all);
  placingReads.set(layers, { read, names: all, instance: vectorTilesModule.instance });

  return read;
};

/** What task `work.input` places in tile `work` of renderer `r` (once the module is loaded), as the engine takes it;
 * undefined if the tile is missing or the request was aborted. A trap of the module (its instance made again) an error
 * of the job */
export const place = async (r: Renderer, work: WorkOf<'place'>): Promise<BigUint64Array<ArrayBuffer> | undefined> => {
  const { z, x, y, id, priority } = work;

  if (!(await loadVectorTilesModule())) throw new Error('isard: no vector tiles module to place things in a tile');

  const task = new PlacingTask(work.input);

  try {
    // The trees' and lamps' style layers, or the furniture's own; read with the tile from now on, once for all its jobs
    const names = task.sourceLayers ?? sourceLayers(r);

    for (const name of names) placingLayers.add(name);

    const layers = await tile(tileUrl(r.tiles, z, x, y), priority);

    if (!layers || aborted.has(id)) return undefined;

    const read = placingRead(layers, names);

    return read && (task.place(read, placingStyle(r)) as BigUint64Array<ArrayBuffer>);
  } catch (error) {
    if (recoverFromTrap(error)) throw new Error('isard: the vector tiles module trapped on a tile', { cause: error });
    throw error;
  } finally {
    task.free();
  }
};
