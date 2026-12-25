/**
 * The companions of the vector layer of a vector basemap (`VectorTiles.vectors`): its fills, lines and buildings cut by
 * the workers into geometry the engine draws. The engine chooses the tiles of
 * the view at each frame (its streaming) and starts their tasks itself (`isard_system::ports::tasks`), its style
 * broadcast to the workers once and restyling its tiles as the application changes it
 * (`isard_layers::vector_tiles::layer`): this layer is the page's side of those tasks (`host`), which runs each on the
 * worker of its source tile and hands its result to the engine.
 */

import type { Tiles3dLayer } from '../../city/tiles3d.api.ts';
import type { BasemapWork } from '../../decoding/basemap/protocol.ts';
import { loadedEngine } from '../../engine-loader.ts';
import { type StyleLayer, styleRasters, vectorKind } from '../../style/vectorstyle.ts';
import type { Drape } from '../../types.ts';
import { latitude, longitude } from '../../util/geo.ts';
import type { Engine, VectorTileTaskHost } from '../../wasm/isard_webgpu.js';
import type { RasterLayer } from '../raster.api.ts';
import { VectorLayerCompanionsApi, type VectorsOptions } from '../vectors.api.ts';
import type { VectorLayerBase } from '../vectors.ts';
import type { VectorTilesContext } from './context.ts';
import type { LoadedStyle } from './style.ts';

/** Whether a style layer draws streets, which glow at night: its id names a road (OpenMapTiles' styles, PLAN IGN's),
 * not its casing, a railway, a path or a tunnel. Said by the engine (`isard_layers::vector_tiles::rules::is_street`):
 * a map has loaded it */
export const isStreet = (layer: StyleLayer): boolean => loadedEngine().isStreet(layer.id);

/** Where a tile's patterns (`names`, its styles pointing at them by index) are in the icon atlas, as the engine's
 * `vectorTileArrived` takes them: five numbers each, x, y, width, height (texels) and pixel ratio, zeros for an image
 * the atlas does not have. The engine cuts them from the sprites given under `prefix` (`Icons.addSprite`) */
export const patternPlaces = (names: readonly string[], engine: Engine, prefix: string): Float32Array => {
  if (names.length === 0) return new Float32Array();

  // Undefined from the stand-in engine between a GPU loss and the next
  const places: Float32Array | undefined = engine.patternPlaces(prefix, [...names]);

  return places ?? new Float32Array(names.length * 5);
};

/** A tile's level, column and row */
type Tile = [z: number, x: number, y: number];

/** The paint properties of the patterns `vectors()` draws, whose images come from the style's sprite */
const PATTERNS = ['fill-pattern', 'background-pattern', 'line-pattern', 'fill-extrusion-pattern'];

/**
 * What a vector layer's `VectorTiles` does for it (`VectorLayerCompanionsApi`, declared in Rust): its 3D buildings, its
 * patterns' places in the icon atlas, the page's side of its tiles' tasks (each run on the worker of its source tile,
 * its result handed to the engine). Each goes to its slice (3D Tiles, labels).
 */
export class VectorLayerCompanions extends VectorLayerCompanionsApi {
  private readonly context: VectorTilesContext;
  private readonly vector: VectorLayerBase;
  /** The 3D buildings over the layer's ground (`buildings3d`) */
  private readonly buildings: Tiles3dLayer | undefined;
  /** The style layers drawn, and the source they are cut from */
  private readonly base: Promise<{ tiles: string; maxzoom: number; layers: StyleLayer[] }>;
  /** The style's sprites among the map's icons, if a layer drawn has a pattern: waited for by the tiles that show some */
  private readonly sprites: Promise<void>;
  /** Resolved once the style is loaded and sent to the engine */
  private readonly loaded: Promise<void>;
  /** The layer's key in the workers, under which its style is broadcast */
  private readonly key: string;
  /** The tasks the engine started, by id, each aborted if the engine cancels it */
  private readonly inFlight = new Map<number, AbortController>();
  /** The page's side of the layer's tasks, which the engine starts after each frame */
  private readonly tasks: VectorTileTaskHost = {
    broadcast: (version, style) => {
      // `style` is a view of the engine's memory: posted as is, the whole memory would be copied to each worker
      this.context.broadcast({ type: 'vectorStyle', key: this.key, version, style: style.slice() });
    },
    start: (id, input, [, , , sz = 0, sx = 0, sy = 0], urgent) => {
      // A task of the same id replaces the one in flight (a tile restyled again); the input is a view of the engine's
      // memory: copied
      this.abort(id);
      this.run(id, input.slice(), [sz, sx, sy], urgent).catch(() => undefined);
    },
    cancel: (id) => this.abort(id),
    forget: (id) => this.abort(id),
  };

  constructor(context: VectorTilesContext, vector: VectorLayerBase, options: VectorsOptions) {
    super();

    const { layers = () => true, extraLayers = [], streets, roofs = 'data' } = options;

    this.context = context;
    this.vector = vector;
    this.key = context.taskKey();
    this.buildings =
      options.buildings3d &&
      context.map.addTiles3d({ ...options.buildings3d, ...(options.before && { before: options.before }) });
    if (this.buildings) {
      vector.companions.push(this.buildings);
      this.buildings.setFacades(options.facades ?? false);
      if (options.drape) this.buildings.setDrape(options.drape);
    }
    this.base = context.ready.then(({ style, tiles, maxzoom }) => ({
      tiles,
      maxzoom,
      // The style's layers kept, then the application's own of the same source
      layers: [...style.layers.filter(layers), ...extraLayers].filter((l) => vectorKind(l) !== undefined),
    }));
    // Reported by the style's `ready`
    this.base.catch(() => undefined);
    this.sprites = context.ready
      .then(({ style }) =>
        [...style.layers.filter(layers), ...extraLayers].some((l) => PATTERNS.some((k) => l.paint?.[k] !== undefined))
          ? context.addSprites()
          : undefined,
      )
      .catch(() => undefined);
    this.loaded = this.base.then(({ layers: list, tiles, maxzoom }) => {
      if (context.destroyed()) return;
      // Their lines glowing at night by `streets`, else the engine's streets
      const lit = streets ? Uint8Array.from(list, (l) => (streets(l) ? 1 : 0)) : new Uint8Array();

      vector.setVectorStyle({ layers: list, lit, tiles, maxzoom, roofs });
    });
    // Reported by the style's `ready`
    this.loaded.catch(() => undefined);
    context.ready
      .then(({ style, rasters }) => this.addRasters(style.layers.filter(layers), rasters))
      .catch(() => undefined);
    context.layers.push(vector);
    // The engine streams the tiles once the style is known (its source's deepest level)
    this.refresh();
    context.stopWith(vector, () => this.abortAll());
  }

  styled(): Promise<void> {
    return this.loaded;
  }

  /** The style's `raster` layers among `layers` (a hillshade, an ortho mixed with its vectors: `styleRasters`) as
   * raster layers of the map under the vector layer, its companions (moved, hidden and removed with it), each at its
   * `raster-opacity` at the camera's zoom; the backgrounds before them drawn under them by the vector layer */
  private addRasters(layers: StyleLayer[], sources: LoadedStyle['rasters']): void {
    const { context, vector } = this;
    const { rasters, under } = styleRasters(layers, sources);

    if (rasters.length === 0 || context.destroyed() || !context.map.hasLayer(vector)) return;

    /** The map's layer of each raster layer of the style, once the zoom has shown it: one its zoom range hides (a
     * hillshade under a city) loads no tile, as MapLibre's */
    const shown: (RasterLayer | undefined)[] = rasters.map(() => undefined);
    const show = () => {
      const { zoom } = context.map.getCamera();

      rasters.forEach(({ source, opacityAt }, i) => {
        const opacity = opacityAt(zoom);
        const layer = shown[i];

        if (layer) {
          if (opacity !== layer.getStyle().opacity) layer.setStyle({ opacity });
        } else if (opacity > 0) {
          const added = context.map.addRaster({
            url: source.tiles,
            size: source.tileSize,
            maxZoom: source.maxzoom,
            opacity,
            // Under those after it in the style
            before: shown.slice(i + 1).find((above) => above !== undefined) ?? vector,
          });

          shown[i] = added;
          vector.companions.push(added);
        }
      });
    };

    show();

    const follow = context.map.on('move', show);

    vector.setUnder(under);
    context.stopWith(vector, follow);
  }

  restyled(): void {
    // Its fills and lines are drawn by the engine into the ground's pages: nothing to redo here
  }

  refresh(): void {
    this.base
      .then(({ maxzoom }) => {
        if (this.context.destroyed()) return;
        this.vector.setLoading({
          firstLevel: 0,
          maxzoom,
          reach: this.context.map.quality.reach,
          tasks: this.tasks,
          abortAll: () => this.abortAll(),
        });
      })
      .catch(() => undefined);
  }

  buildings3d(): Tiles3dLayer | undefined {
    return this.buildings;
  }

  setFacades(facades: boolean): void {
    this.buildings?.setFacades(facades);
  }

  setDrape(drape?: Drape): void {
    this.buildings?.setDrape(drape);
  }

  /** Where 3D buildings stand over source tile `source` (none known: the style's buildings kept) */
  private async coveredOver([z, x, y]: Tile): Promise<{ covered?: number[] }> {
    const n = 2 ** z;
    const covered = await this.buildings
      ?.coverage([longitude(x / n), latitude((y + 1) / n), longitude((x + 1) / n), latitude(y / n)])
      .catch(() => undefined);

    return covered?.length ? { covered } : {};
  }

  /** Task `id` of tile `tile` run on the worker of its source tile, its result handed to the engine; a failure told to
   * the engine, which asks for the tile again after a pause */
  private async run(id: number, input: Uint8Array, source: Tile, urgent: boolean): Promise<void> {
    const controller = new AbortController();

    this.inFlight.set(id, controller);
    try {
      const [z, x, y] = source;
      const covered = await this.coveredOver(source);
      const work: BasemapWork = {
        type: 'vectors',
        key: this.key,
        input,
        // 'low' for the others: a browser that gives `fetch` one priority for 'high' and 'auto' (Chrome) would hand
        // its connections to the tiles in any order, a tile far away before the ones at the screen's center
        priority: urgent ? 'high' : 'low',
        ...covered,
      };
      // The worker reports its own failures (a download, a trap of its module)
      const answer = await this.context.request(z, x, y, work, controller.signal).catch(() => undefined);

      // Its patterns' images given to the engine before it (as MapLibre's tiles wait for the images they show); a tile
      // without patterns does not wait for the sprites
      if (answer && 'vectors' in answer && answer.vectors.patterns.length > 0) await this.sprites;
      if (controller.signal.aborted) return;
      if (!answer || !('vectors' in answer)) {
        this.vector.tileFailed(id);

        return;
      }
      const { engine } = this.context.map;

      this.vector.setTile(id, answer.vectors, patternPlaces(answer.vectors.patterns, engine, this.context.iconPrefix));
    } finally {
      if (this.inFlight.get(id) === controller) this.inFlight.delete(id);
    }
  }

  /** Aborts task `id` if it is in flight */
  private abort(id: number): void {
    this.inFlight.get(id)?.abort();
    this.inFlight.delete(id);
  }

  /** Aborts every task in flight */
  private abortAll(): void {
    this.inFlight.forEach((controller) => {
      controller.abort();
    });
    this.inFlight.clear();
  }
}
