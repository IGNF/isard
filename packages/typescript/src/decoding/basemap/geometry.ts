/** A vector tile prepared for the engine by the vector tiles module, in one call (`isard-layers::vector_tiles::prepare`):
 * the fills, lines and buildings of `vectors()` styled per feature, cut to the tile and made ready for the GPU, copied
 * out of the module's memory into one buffer handed over to the page; or their styles alone, the style's paint changed */

import type { RoofMode } from '../../city/roofs.ts';
import { tileUrl } from '../../util/geo.ts';
import {
  prepareVectorTile,
  RoofMode as Roofs,
  styleVectorTile,
  VectorStyle,
  VectorTileAt,
} from '../../wasm/isard_vector_tiles.js';
import { loadVectorTilesModule, recoverFromTrap, vectorTilesModule } from './module.ts';
import type { TileStyles, TileVectors, WorkOf } from './protocol.ts';
import { aborted, type Renderer, renderers, tile, tileBytes } from './tiles.ts';

/** Operators of the styles' expressions the module does not know, already reported */
const unsupported = new Set<string>();

/** A renderer's layers compiled by the vector tiles module: once, and again after a trap of the module (the objects of
 * its former instance gone with it); an operator it does not know reported once */
const compiledStyle = (r: Renderer): VectorStyle => {
  if (r.style?.instance === vectorTilesModule.instance) return r.style.value;

  const value = new VectorStyle(JSON.stringify(r.layers));

  value
    .unsupported()
    .filter((op) => !unsupported.has(op))
    .forEach((op) => {
      unsupported.add(op);
      console.warn(`isard: the style expression "${op}" is not supported`);
    });
  r.style = { value, instance: vectorTilesModule.instance };

  return value;
};

/** A call of the vector tiles module; a trap of it (its instance made again) an error of the tile */
const moduleCall = <T>(tileAt: string, call: () => T): T => {
  try {
    return call();
  } catch (error) {
    if (recoverFromTrap(error)) {
      throw new Error(`isard: the vector tiles module trapped on the vector tile ${tileAt}`, { cause: error });
    }

    throw error;
  }
};

/** The module's `RoofMode` of the SDK's */
const ROOF_MODES: Record<RoofMode, Roofs> = { data: Roofs.Data, generated: Roofs.Generated, flat: Roofs.Flat };

/** A tile's source tile: its decoded layers (the properties of its features) and its bytes, from the tile of the
 * source's deepest level past it (overzoom); undefined if the request was aborted */
const sourceTile = async (r: Renderer, work: WorkOf<'vectors'>) => {
  const { z, x, y, id, priority } = work;
  const d = Math.max(0, z - r.maxzoom);
  const at: [number, number, number] = [z - d, Math.floor(x / 2 ** d), Math.floor(y / 2 ** d)];
  const url = tileUrl(r.tiles, ...at);
  const layers = await tile(url, priority, id);

  if (aborted.has(id)) return undefined;
  if (!(await loadVectorTilesModule()))
    throw new Error(`isard: no vector tiles module to prepare the tile ${z}/${x}/${y}`);
  // The renderer restyled or dropped while the tile was fetched: its style freed, the tile asked for again (a failed
  // request, not reported)
  if (renderers.get(work.key) !== r)
    throw new Error(`isard: the style changed while the vector tile ${z}/${x}/${y} was fetched`);

  // No tile there: its backgrounds alone
  return { tile: at, bytes: (layers && tileBytes.get(layers)) ?? new Uint8Array() };
};

/** The styles alone of a tile's features in the renderer's layers, as `tileVectors` gives them (its paint changed:
 * the same features, in the same order) */
export const tileStyles = async (r: Renderer, work: WorkOf<'vectors'>): Promise<TileStyles | undefined> => {
  const source = await sourceTile(r, work);

  if (!source) return undefined;

  const { z, x, y, deepest = r.maxzoom, covered = [] } = work;

  return moduleCall(`${z}/${x}/${y}`, () => {
    const t = styleVectorTile(
      compiledStyle(r),
      source.bytes,
      new VectorTileAt(z, x, y, r.maxzoom, deepest),
      Float64Array.from(covered),
    );
    const out = { styles: t.styles(), patterns: t.patterns() };

    t.free();

    return out;
  });
};

/**
 * The fills, lines, circles and buildings of a tile's features in the renderer's layers, prepared by the vector tiles
 * module (styled, cut to the tile in Mercator [0, 1] and made ready for the GPU), with each feature's properties;
 * undefined if the request was aborted
 */
export const tileVectors = async (r: Renderer, work: WorkOf<'vectors'>): Promise<TileVectors | undefined> => {
  const source = await sourceTile(r, work);

  if (!source) return undefined;

  const { z, x, y, deepest = r.maxzoom, roofs = 'data', covered = [], prism = false, withSource = false } = work;
  const { packed, patterns } = moduleCall(`${z}/${x}/${y}`, () => {
    const t = prepareVectorTile(
      compiledStyle(r),
      source.bytes,
      new VectorTileAt(z, x, y, r.maxzoom, deepest),
      Float64Array.from(covered),
      ROOF_MODES[roofs],
      prism,
    );
    const read = { packed: t.packed(), patterns: t.patterns() };

    t.free();

    return read;
  });

  return {
    packed,
    patterns,
    // Its source tile's bytes once per source tile, a copy transferred: the worker's cache keeps its own for the tiles
    // still to cut from it
    source: withSource ? { tile: source.tile, bytes: source.bytes.slice() } : { tile: source.tile },
  };
};
