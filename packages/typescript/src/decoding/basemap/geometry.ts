/** A vector tile prepared for the engine by the vector tiles module, in one call (`isard-layers::vector_tiles::prepare`):
 * the fills, lines and buildings of `vectors()` styled per feature, cut to the tile and made ready for the GPU, copied
 * out of the module's memory into one buffer handed over to the page; or their styles alone, the style's paint changed */

import type { RoofMode } from '../../city/roofs.ts';
import type { Value } from '../../data/mvt.ts';
import { tileUrl } from '../../util/geo.ts';
import {
  preparedVectorTileArrays,
  prepareVectorTile,
  RoofMode as Roofs,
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

/** The module's `RoofMode` of the SDK's */
const ROOF_MODES: Record<RoofMode, Roofs> = { data: Roofs.Data, generated: Roofs.Generated, flat: Roofs.Flat };

/** A tile's source tile: its decoded layers (the properties of its features) and its bytes, from the tile of the
 * source's deepest level past it (overzoom); undefined if the request was aborted */
const sourceTile = async (r: Renderer, work: WorkOf<'vectors'>) => {
  const { z, x, y, id, priority } = work;
  const d = Math.max(0, z - r.maxzoom);
  const layers = await tile(tileUrl(r.tiles, z - d, Math.floor(x / 2 ** d), Math.floor(y / 2 ** d)), priority, id);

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

/** The arrays of a prepared tile by their names (`PREPARED_ARRAYS` of the vector tiles module), each with the type of
 * its numbers */
const ARRAYS = {
  styles: 'f32',
  /** Per styled feature, its layer among `layerNames` and its index in that layer (a background's layer past them) */
  features: 'u32',
  sublayer: 'u16',
  fillPoints: 'f64',
  ringStart: 'u32',
  polygonStart: 'u32',
  fillFeature: 'u32',
  fillStart: 'u32',
  circlePoints: 'f64',
  circleFeature: 'u32',
  circleStart: 'u32',
  vertices: 'u8',
  indices: 'u32',
  fillRanges: 'u32',
  pieces: 'u8',
  lineTable: 'f32',
  lineRanges: 'u32',
  blocks: 'u8',
  blockIndices: 'u32',
  blockRanges: 'u32',
  bounds: 'f64',
} as const;

type ArrayName = keyof typeof ARRAYS;
/** The names of the arrays of numbers of type `T` */
type NamesOf<T> = { [K in ArrayName]: (typeof ARRAYS)[K] extends T ? K : never }[ArrayName];

/** A prepared tile's arrays copied out of the module's memory into one buffer, each at a multiple of 8 bytes, viewed by
 * their names */
class PreparedArrays {
  private readonly buffer: ArrayBuffer;
  /** Each array's offset and length in the buffer (bytes) */
  private readonly places = new Map<string, [offset: number, length: number]>();

  /** The arrays `layout` says where they are, in the order of `preparedVectorTileArrays` */
  constructor(layout: Uint32Array) {
    const memory = new Uint8Array(vectorTilesMemory().buffer);
    const names = preparedVectorTileArrays();
    const room = (k: number) => Math.ceil((layout[k * 2 + 1] ?? 0) / 8) * 8;
    let offset = 0;

    this.buffer = new ArrayBuffer(names.reduce((sum, _, k) => sum + room(k), 0));
    names.forEach((name, k) => {
      const [pointer = 0, length = 0] = [layout[k * 2], layout[k * 2 + 1]];

      new Uint8Array(this.buffer).set(memory.subarray(pointer, pointer + length), offset);
      this.places.set(name, [offset, length]);
      offset += room(k);
    });
  }

  /** The array `name`, a view of the buffer */
  view(name: NamesOf<'f32'>): Float32Array;
  view(name: NamesOf<'f64'>): Float64Array;
  view(name: NamesOf<'u8'>): Uint8Array;
  view(name: NamesOf<'u16'>): Uint16Array;
  view(name: NamesOf<'u32'>): Uint32Array;
  view(name: ArrayName): Float32Array | Float64Array | Uint8Array | Uint16Array | Uint32Array {
    const [at, length] = this.places.get(name) ?? [0, 0];

    switch (ARRAYS[name]) {
      case 'f32':
        return new Float32Array(this.buffer, at, length / 4);
      case 'f64':
        return new Float64Array(this.buffer, at, length / 8);
      case 'u8':
        return new Uint8Array(this.buffer, at, length);
      case 'u16':
        return new Uint16Array(this.buffer, at, length / 2);
      case 'u32':
        return new Uint32Array(this.buffer, at, length / 4);
    }
  }
}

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
    const read = { arrays: new PreparedArrays(t.layout()), patterns: t.patterns(), names: t.layerNames() };

    t.free();

    return read;
  });
  // Each feature's properties, read from the worker's decoded tile (a background's none)
  const features = arrays.view('features');
  const layers = names.map((name) => source.layers?.get(name));
  const properties = Array.from({ length: features.length / 2 }, (_, f): Record<string, Value> => {
    const layer = layers[features[f * 2] ?? -1];

    return layer?.features[features[f * 2 + 1] ?? 0]?.properties ?? {};
  });

  return {
    fills: {
      points: arrays.view('fillPoints'),
      ringStart: arrays.view('ringStart'),
      polygonStart: arrays.view('polygonStart'),
      feature: arrays.view('fillFeature'),
      fillStart: arrays.view('fillStart'),
    },
    circles: {
      points: arrays.view('circlePoints'),
      feature: arrays.view('circleFeature'),
      circleStart: arrays.view('circleStart'),
    },
    styles: arrays.view('styles'),
    patterns,
    properties,
    sublayer: arrays.view('sublayer'),
    mesh: {
      vertices: arrays.view('vertices'),
      indices: arrays.view('indices'),
      fillRanges: arrays.view('fillRanges'),
      prism,
      pieces: arrays.view('pieces'),
      lineTable: arrays.view('lineTable'),
      lineRanges: arrays.view('lineRanges'),
      blocks: arrays.view('blocks'),
      blockIndices: arrays.view('blockIndices'),
      blockRanges: arrays.view('blockRanges'),
      bounds: arrays.view('bounds'),
    },
  };
};
