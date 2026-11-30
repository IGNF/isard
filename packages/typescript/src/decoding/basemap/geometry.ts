/** A vector tile prepared for the engine by the vector tiles module, in one call (`isard-layers::vector_tiles::prepare`):
 * the fills, lines and buildings of `vectors()` styled per feature, cut to the tile and made ready for the GPU, copied
 * out of the module's memory into one buffer handed over to the page; or their styles alone, the style's paint changed */

import type { RoofMode } from '../../city/roofs.ts';
import type { Value } from '../../data/mvt.ts';
import { tileUrl } from '../../util/geo.ts';
import {
  prepareVectorTile,
  styleVectorTile,
  VectorStyle,
  VectorTileAt,
  vectorTilesMemory,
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

/** How the module numbers a `RoofMode` */
const ROOF_MODES: Record<RoofMode, number> = { data: 0, generated: 1, flat: 2 };

/** A tile's source tile: its decoded layers (the properties of its features) and its bytes, from the tile of the
 * source's deepest level past it (overzoom); undefined if the request was aborted */
const sourceTile = async (r: Renderer, work: WorkOf<'vectors'>) => {
  const { z, x, y, id, priority } = work;
  const d = Math.max(0, z - r.maxzoom);
  const layers = await tile(tileUrl(r.tiles, z - d, Math.floor(x / 2 ** d), Math.floor(y / 2 ** d)), priority);

  if (aborted.has(id)) return undefined;
  if (!(await loadVectorTilesModule()))
    throw new Error(`isard: no vector tiles module to prepare the tile ${z}/${x}/${y}`);
  // The renderer restyled or dropped while the tile was fetched: its style freed, the tile asked for again (a failed
  // request, not reported)
  if (renderers.get(work.key) !== r)
    throw new Error(`isard: the style changed while the vector tile ${z}/${x}/${y} was fetched`);

  // No tile there: its backgrounds alone
  return { layers, bytes: (layers && tileBytes.get(layers)) ?? new Uint8Array() };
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

/** Where `PreparedVectorTile.layout` puts each array, in its order: the typed array it is read as */
const LAYOUT = [
  Float32Array, // styles
  Uint32Array, // features: layer and index each
  Uint16Array, // sublayer
  Float64Array, // fills.points
  Uint32Array, // fills.ringStart
  Uint32Array, // fills.polygonStart
  Uint32Array, // fills.feature
  Uint32Array, // fills.fillStart
  Float64Array, // circles.points
  Uint32Array, // circles.feature
  Uint32Array, // circles.circleStart
  Uint8Array, // mesh.vertices
  Uint32Array, // mesh.indices
  Uint32Array, // mesh.fillRanges
  Uint8Array, // mesh.pieces
  Float32Array, // mesh.lineTable
  Uint32Array, // mesh.lineRanges
  Uint8Array, // mesh.blocks
  Uint32Array, // mesh.blockIndices
  Uint32Array, // mesh.blockRanges
  Float64Array, // mesh.bounds
] as const;

/** The arrays `layout` says where they are, copied out of the module's memory into one buffer (each at a multiple of 8
 * bytes), viewed as their types */
const copiedOut = (layout: Uint32Array) => {
  const memory = new Uint8Array((vectorTilesMemory() as WebAssembly.Memory).buffer);
  const offsets = LAYOUT.map((_, k) => layout[k * 2 + 1] ?? 0).reduce<number[]>(
    (at, length, k) => [...at, (at[k] ?? 0) + Math.ceil(length / 8) * 8],
    [0],
  );
  const buffer = new ArrayBuffer(offsets[LAYOUT.length] ?? 0);
  const bytes = new Uint8Array(buffer);

  return LAYOUT.map((Type, k) => {
    const [pointer = 0, length = 0] = [layout[k * 2], layout[k * 2 + 1]];
    const offset = offsets[k] ?? 0;

    bytes.set(memory.subarray(pointer, pointer + length), offset);

    return new Type(buffer, offset, length / Type.BYTES_PER_ELEMENT);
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

  const { z, x, y, deepest = r.maxzoom, roofs = 'data', covered = [], prism = false } = work;
  const { arrays, patterns, names } = moduleCall(`${z}/${x}/${y}`, () => {
    const t = prepareVectorTile(
      compiledStyle(r),
      source.bytes,
      new VectorTileAt(z, x, y, r.maxzoom, deepest),
      Float64Array.from(covered),
      ROOF_MODES[roofs],
      prism,
    );
    const read = { arrays: copiedOut(t.layout()), patterns: t.patterns(), names: t.layerNames() };

    t.free();

    return read;
  });
  const [styles, features, sublayer, points, ringStart, polygonStart, feature, fillStart] = arrays;
  const [circlePoints, circleFeature, circleStart, vertices, indices, fillRanges, pieces, lineTable] = arrays.slice(8);
  const [lineRanges, blocks, blockIndices, blockRanges, bounds] = arrays.slice(16);
  // Each feature's properties, read from the worker's decoded tile (a background's none)
  const layers = names.map((name) => source.layers?.get(name));
  const properties = Array.from({ length: (features?.length ?? 0) / 2 }, (_, f): Record<string, Value> => {
    const layer = layers[features?.[f * 2] ?? -1];

    return layer?.features[features?.[f * 2 + 1] ?? 0]?.properties ?? {};
  });

  return {
    fills: { points, ringStart, polygonStart, feature, fillStart },
    circles: { points: circlePoints, feature: circleFeature, circleStart },
    styles,
    patterns,
    properties,
    sublayer,
    mesh: {
      vertices,
      indices,
      fillRanges,
      prism,
      pieces,
      lineTable,
      lineRanges,
      blocks,
      blockIndices,
      blockRanges,
      bounds,
    },
  } as TileVectors;
};
