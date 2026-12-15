/**
 * Mapbox Vector Tiles (MVT 2.1) as the workers' jobs read them. A tile is read by isard's one reader, in Rust
 * (`isard-layers::vector_tiles::mvt`, through the vector tiles module, which must be loaded first:
 * `decoding/basemap/module.ts`); its layers' columns are copied once out of the module's memory into typed arrays,
 * in a few calls a tile whatever its number of layers, kept in the worker's cache of tiles while other tiles are read.
 *
 * Coordinates are in tile units (`extent`, usually 4096 across, y down). Points are lists of points, lines lists of
 * lines, polygons lists of rings (the outer ones clockwise in tile coordinates, holes the other way round, each closed:
 * its first point again at its end), as `@mapbox/vector-tile` reads them (`tests/fixtures/mvt.json`).
 */

import { readVectorTile, type VectorTile, vectorTilesMemory } from '../wasm/isard_vector_tiles.js';

export type Value = string | number | boolean;

/** A point list: x0, y0, x1, y1… in tile units */
export type Ring = ArrayLike<number>;

/** A feature's geometry type, numbered as MVT numbers it (`GeometryType` of the Rust reader): 0 not said, 1 point,
 * 2 line, 3 polygon */
export type GeometryType = 0 | 1 | 2 | 3;

const isGeometryType = (n: number | undefined): n is GeometryType => n === 0 || n === 1 || n === 2 || n === 3;

export interface TileFeature {
  /** Its geometry type (MapLibre's `VectorTileFeature.type`) */
  readonly type: GeometryType;
  /** Its properties (an object made from its layer's keys and values when read, kept for the task) */
  readonly properties: Record<string, Value>;
  /** Point lists (views made as they are read, of one buffer for its whole layer) */
  readonly geometry: readonly Ring[];
}

/**
 * A layer's columns, as the reader gives them: every point, one feature's after the other, and where each point list
 * starts; every property, a key's index then a value's, and where each feature's start; per feature, its first point
 * list and its first property (each column ending with the end)
 */
interface Store {
  geometryTypes: Uint8Array;
  points: Int32Array;
  pointListStart: Uint32Array;
  featureListStart: Uint32Array;
  tags: Uint32Array;
  featureTagStart: Uint32Array;
  keys: string[];
  values: Value[];
  /** The properties' objects made in the current task, per feature: the layers of a style read a feature's again and
   * again, the tile kept only as buffers between tasks */
  made?: Record<string, Value>[] | undefined;
}

/**
 * A feature: its index in its layer's `Store`, its point lists' views made each time they are read, its properties'
 * object once a task. A city's tile holds some hundred thousand points in thirty thousand lists and a hundred thousand
 * properties: as arrays and objects, which a worker's full collections go through again and again, some 15 MB of its
 * heap a tile; in buffers, under 3 MB
 */
class Feature implements TileFeature {
  constructor(
    private readonly store: Store,
    private readonly index: number,
  ) {}

  get type(): GeometryType {
    const type = this.store.geometryTypes[this.index];

    return isGeometryType(type) ? type : 0;
  }

  get geometry(): Int32Array[] {
    const { points, pointListStart, featureListStart } = this.store;
    const lists: Int32Array[] = [];
    const end = featureListStart[this.index + 1] ?? 0;

    for (let l = featureListStart[this.index] ?? 0; l < end; l += 1) {
      lists.push(points.subarray((pointListStart[l] ?? 0) * 2, (pointListStart[l + 1] ?? 0) * 2));
    }

    return lists;
  }

  get properties(): Record<string, Value> {
    const { store } = this;

    if (!store.made) {
      store.made = [];
      setTimeout(() => {
        store.made = undefined;
      });
    }

    const made = store.made[this.index] ?? this.made();

    store.made[this.index] = made;

    return made;
  }

  private made(): Record<string, Value> {
    const { tags, keys, values, featureTagStart } = this.store;
    const out: Record<string, Value> = {};
    const end = (featureTagStart[this.index + 1] ?? 0) * 2;

    // The reader checked the tags against the keys and values
    for (let t = (featureTagStart[this.index] ?? 0) * 2; t < end; t += 2) {
      out[keys[tags[t] ?? 0] ?? ''] = values[tags[t + 1] ?? 0] ?? '';
    }

    return out;
  }
}

export interface TileLayer {
  extent: number;
  features: TileFeature[];
  /** The heap it takes, about (`decodedBytes`) */
  bytes: number;
}

const utf8 = new TextDecoder();

/** The heap a decoded tile takes, about (bytes): its features, their tags and coordinates, its keys and values
 * (measured on a city's tile in Bun's JavaScriptCore, Safari's engine) */
export const decodedBytes = (tile: Map<string, TileLayer>): number =>
  [...tile.values()].reduce((sum, layer) => sum + layer.bytes, 0);
/** A feature, about (bytes) */
const FEATURE_BYTES = 70;
/** A key or a value (a string's characters counted apart), about (bytes) */
const VALUE_BYTES = 40;

/**
 * Reads a tile, every layer of it. The vector tiles module must be loaded (`loadVectorTilesModule`). `keep`: the
 * layers `names` whose reading stays in the module, given to `take` (to free; not given if the tile has none of
 * them): things are placed in the tile from it without reading it again (`city/worker/placed.ts`)
 *
 * @throws Error the tile is malformed (a field cut short, a property past its layer's keys, a geometry's command past
 * its coordinates): none of it is read
 */
export const decode = (
  bytes: Uint8Array,
  keep?: { names: readonly string[]; take: (read: VectorTile) => void },
): Map<string, TileLayer> => {
  const tile = readVectorTile(bytes);
  const layers = new Map<string, TileLayer>();
  let kept: VectorTile | undefined;

  try {
    // Where the columns are in the module's memory (`VectorTile::columns`), read in their order: the number of layers,
    // then per layer its extent and each column as a pointer and a length
    const header = tile.columns();
    const memory = vectorTilesMemory().buffer;
    let at = 1;
    const next = () => header[at++] ?? 0;
    const bytesAt = () => new Uint8Array(memory, next(), next());
    const uint32At = () => new Uint32Array(memory, next(), next());

    for (let l = 0; l < (header[0] ?? 0); l += 1) {
      const extent = next();
      const name = utf8.decode(bytesAt());
      // The layer's text decoded at once, each key or value a slice of it (five times as fast as a decoding each)
      const text = utf8.decode(bytesAt());
      // The columns kept are copied out of the module's memory: the worker keeps its tiles while it reads others
      const geometryTypes = bytesAt().slice();
      const valueTypes = bytesAt();
      const points = new Int32Array(memory, next(), next()).slice();
      const pointListStart = uint32At().slice();
      const featureListStart = uint32At().slice();
      const tags = uint32At().slice();
      const featureTagStart = uint32At().slice();
      const keyText = uint32At();
      const valueText = uint32At();
      const valueNumbers = new Float64Array(memory, next(), next());
      const string = (ranges: Uint32Array, i: number) => text.slice(ranges[i * 2], ranges[i * 2 + 1]);
      // A value's type (`ValueType` of the Rust reader): 0 a string, 1 a number, 2 a boolean
      const values = Array.from(valueTypes, (valueType, i): Value => {
        if (valueType === 0) return string(valueText, i);

        return valueType === 1 ? (valueNumbers[i] ?? 0) : valueNumbers[i] !== 0;
      });
      const store: Store = {
        geometryTypes,
        points,
        pointListStart,
        featureListStart,
        tags,
        featureTagStart,
        keys: Array.from({ length: keyText.length / 2 }, (_, i) => string(keyText, i)),
        values,
      };
      const features = Array.from(store.geometryTypes, (_, i) => new Feature(store, i));
      const strings = [...store.keys, ...values].reduce(
        (n: number, v) => n + VALUE_BYTES + (typeof v === 'string' ? v.length : 0),
        0,
      );
      const columns = [store.geometryTypes, store.points, store.pointListStart, store.featureListStart, store.tags];
      const bytes =
        features.length * FEATURE_BYTES +
        columns.reduce((n, column) => n + column.byteLength, store.featureTagStart.byteLength) +
        strings;

      layers.set(name, { extent, features, bytes });
    }

    if (keep?.names.some((name) => layers.has(name))) {
      tile.keepLayers([...keep.names]);
      kept = tile;
    }
  } finally {
    if (!kept) tile.free();
  }

  if (kept) keep?.take(kept);

  return layers;
};
