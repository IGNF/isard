/**
 * The things placed in a vector tile (trees, street lamps, street furniture): placed by the vector tiles module
 * (`isard_layers::city::placed`: `placeTrees`, `placeLamps`, `placeFurniture`) from its reading of the tile the worker's
 * cache keeps (`placingReads`: the tile read once for all its jobs), the same each time the tile is cut. Six numbers
 * each (`PLACED_NUMBERS`).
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
import {
  furnitureLayers,
  PlacingStyle,
  placeFurniture,
  placeLamps,
  placeTrees,
  readVectorTile,
  type VectorTile,
} from '../../wasm/isard_vector_tiles.js';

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

/** What the module placed in tile `work` of renderer `r` from the tile's layers `of` names (once the module is loaded:
 * `place`, given its reading);
 * undefined if the tile is missing or the request was aborted. A trap of the module (its instance made again) an error
 * of the job */
const placedIn = async (
  r: Renderer,
  work: WorkOf<'trees' | 'lamps' | 'furniture'>,
  of: () => readonly string[],
  place: (read: VectorTile, tile: Uint32Array) => Float64Array,
): Promise<Float64Array | undefined> => {
  const { z, x, y, id, priority } = work;

  if (!(await loadVectorTilesModule())) throw new Error('isard: no vector tiles module to place things in a tile');

  const names = of();

  // Read with the tile from now on, the tile read once for all its jobs
  for (const name of names) placingLayers.add(name);

  const layers = await tile(tileUrl(r.tiles, z, x, y), priority);

  if (!layers || aborted.has(id)) return undefined;

  try {
    const read = placingRead(layers, names);

    return read && place(read, Uint32Array.of(z, x, y));
  } catch (error) {
    if (recoverFromTrap(error)) throw new Error('isard: the vector tiles module trapped on a tile', { cause: error });

    throw error;
  }
};

/** The trees over the polygons of the renderer's layers, `spacing[s]` metres apart on its layer `s`, at most about
 * `maxTrees` */
export const trees = (r: Renderer, work: WorkOf<'trees'>) =>
  placedIn(
    r,
    work,
    () => sourceLayers(r),
    (read, at) => placeTrees(placingStyle(r), read, at, Float64Array.from(work.spacing), work.maxTrees),
  );

/** The street lamps along the lines of the renderer's layers, `spacing` metres apart, at most `maxLamps` */
export const lamps = (r: Renderer, work: WorkOf<'lamps'>) =>
  placedIn(
    r,
    work,
    () => sourceLayers(r),
    (read, at) => placeLamps(placingStyle(r), read, at, work.spacing, work.maxLamps),
  );

/** The street furniture of OpenMapTiles' layers, at most `maxObjects` */
export const furniture = (r: Renderer, work: WorkOf<'furniture'>) =>
  placedIn(r, work, furnitureLayers, (read, at) => placeFurniture(read, at, work.maxObjects));
