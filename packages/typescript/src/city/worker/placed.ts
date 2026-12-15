/**
 * The things placed in a vector tile (trees, street lamps, street furniture): placed by the vector tiles module
 * (`isard_layers::city::placed`: `placeTrees`, `placeLamps`, `placeFurniture`) from the tile's bytes, through the
 * worker's cache of tiles, the same each time the tile is cut. Six numbers each (`PLACED_NUMBERS`).
 */

import { loadVectorTilesModule, recoverFromTrap, vectorTilesModule } from '../../decoding/basemap/module.ts';
import type { WorkOf } from '../../decoding/basemap/protocol.ts';
import { aborted, type Renderer, tile, tileBytes } from '../../decoding/basemap/tiles.ts';
import { tileUrl } from '../../util/geo.ts';
import { PlacingStyle, placeFurniture, placeLamps, placeTrees } from '../../wasm/isard_vector_tiles.js';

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

/** What the module placed in tile `work` of renderer `r` (`place`, given the tile's bytes); undefined if the tile is
 * missing or the request was aborted. A trap of the module (its instance made again) an error of the job */
const placedIn = async (
  r: Renderer,
  work: WorkOf<'trees' | 'lamps' | 'furniture'>,
  place: (bytes: Uint8Array, tile: Uint32Array) => Float64Array,
): Promise<Float64Array | undefined> => {
  const { z, x, y, id, priority } = work;
  const layers = await tile(tileUrl(r.tiles, z, x, y), priority);
  const bytes = layers && tileBytes.get(layers);

  if (!bytes || aborted.has(id)) return undefined;
  if (!(await loadVectorTilesModule())) throw new Error('isard: no vector tiles module to place things in a tile');

  try {
    return place(bytes, Uint32Array.of(z, x, y));
  } catch (error) {
    if (recoverFromTrap(error)) throw new Error('isard: the vector tiles module trapped on a tile', { cause: error });

    throw error;
  }
};

/** The trees over the polygons of the renderer's layers, `spacing[s]` metres apart on its layer `s`, at most about
 * `maxTrees` */
export const trees = (r: Renderer, work: WorkOf<'trees'>) =>
  placedIn(r, work, (bytes, at) =>
    placeTrees(placingStyle(r), bytes, at, Float64Array.from(work.spacing), work.maxTrees),
  );

/** The street lamps along the lines of the renderer's layers, `spacing` metres apart, at most `maxLamps` */
export const lamps = (r: Renderer, work: WorkOf<'lamps'>) =>
  placedIn(r, work, (bytes, at) => placeLamps(placingStyle(r), bytes, at, work.spacing, work.maxLamps));

/** The street furniture of OpenMapTiles' layers, at most `maxObjects` */
export const furniture = (r: Renderer, work: WorkOf<'furniture'>) =>
  placedIn(r, work, (bytes, at) => placeFurniture(bytes, at, work.maxObjects));
