/**
 * The companions of the vector layer of a vector basemap (`VectorTiles.vectors`): its fills, lines and buildings cut by
 * the workers into geometry the engine draws. The engine chooses the tiles of
 * the view at each frame (its streaming) and starts their tasks itself (`isard_system::ports::tasks`), its style
 * broadcast to the workers once and restyling its tiles as the application changes it
 * (`isard_layers::vector_tiles::layer`): this layer is the page's side of those tasks (a `TaskHost` of its own, tasks
 * named `vectors`), which runs each on the worker of its source tile and hands its result to the engine.
 */

import type { Tiles3dLayer } from '../../city/tiles3d.api.ts';
import { loadedEngine } from '../../engine-loader.ts';
import type { StyleLayer } from '../../style/style.ts';
import { warnOfUnsupported } from '../../style/unsupported.ts';
import type { Drape } from '../../types.ts';
import { latitude, longitude } from '../../util/geo.ts';
import type { Engine, TaskHost } from '../../wasm/isard_webgpu.js';
import type { RasterLayer } from '../raster.api.ts';
import { VectorLayerCompanionsApi, type VectorsOptions } from '../vectors.api.ts';
import type { VectorLayerBase } from '../vectors.ts';
import type { VectorTilesContext } from './context.ts';
import { type EngineStyle, keptLayers, type LoadedStyle } from './style.ts';

/** Whether a style layer draws streets, which glow at night: its id names a road (OpenMapTiles' styles, PLAN IGN's),
 * not its casing, a railway, a path or a tunnel. Said by the engine (`isard_layers::vector_tiles::rules::is_street`):
 * a map has loaded it */
export const isStreet = (layer: StyleLayer): boolean => loadedEngine().isStreet(layer.id);

/** Where a tile's patterns (`names`, its styles pointing at them by index) are in the icon atlas, as the engine's
 * `vectorTileArrived` takes them: five numbers each, x, y, width, height (texels) and pixel ratio, zeros for an image
 * the atlas does not have. The engine cuts them from the sprites given under `prefix` (`Icons.addSprites`) */
export const patternPlaces = (names: readonly string[], engine: Engine, prefix: string): Float32Array => {
  if (names.length === 0) return new Float32Array();

  // Undefined from the stand-in engine between a GPU loss and the next
  const places: Float32Array | undefined = engine.patternPlaces(prefix, [...names]);

  return places ?? new Float32Array(names.length * 5);
};

/** Whether a vector tile's failure was reported: the first one only, whichever layer met it (the others fail as it
 * does, asked for again later) */
let failureReported = false;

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
  /** The style's sprites among the map's icons, if a layer drawn has a pattern: waited for by the tiles that show
   * some */
  private readonly sprites: Promise<void>;
  /** Resolved once the style is loaded and sent to the engine; rejected if either fails, already reported then */
  private readonly loaded: Promise<void>;
  /** The layer's key in the workers, under which its style is broadcast */
  private readonly key: number;
  /** The tasks the engine started, by id, each aborted if the engine cancels it */
  private readonly inFlight = new Map<number, AbortController>();
  /** The page's side of the layer's tasks, which the engine starts after each frame */
  private readonly tasks: TaskHost = {
    broadcast: (_task, version, style) => {
      // `style` is a view of the engine's memory: posted as is, the whole memory would be copied to each worker
      this.context.broadcastLayerState('vectors', this.key, version, style.slice());
    },
    start: (_task, id, input, source, urgent) => {
      // A task of the same id replaces the one in flight (a tile restyled again); the input is a view of the engine's
      // memory: copied
      this.abort(id);
      this.run(id, input.slice(), source, urgent).catch(() => undefined);
    },
    cancel: (_task, id) => this.abort(id),
    forget: (_task, id) => this.abort(id),
  };

  constructor(context: VectorTilesContext, vector: VectorLayerBase, options: VectorsOptions) {
    super();

    const { layers = () => true } = options;

    this.context = context;
    this.vector = vector;
    this.key = context.newLayerKey('vectors');
    this.buildings =
      options.buildings3d &&
      context.map.addTiles3d({ ...options.buildings3d, ...(options.before && { before: options.before }) });
    if (this.buildings) {
      vector.companions.push(this.buildings);
      this.buildings.setFacades(options.facades ?? false);
      if (options.drape) this.buildings.setDrape(options.drape);
    }
    context.ready
      .then(({ style, rasters }) => this.addRasters(style.layers.filter(layers), rasters))
      .catch(() => undefined);

    const hasPatterns = context.ready.then((loaded) => !context.destroyed() && this.sendStyle(loaded, options));

    this.loaded = hasPatterns.then(() => undefined);
    // Reported by the style's `ready`, or by `sendStyle`
    this.loaded.catch(() => undefined);
    // As the style; the sprites that did not load are reported by `VectorTiles`
    this.sprites = hasPatterns.then((some) => (some ? context.addSprites() : undefined)).catch(() => undefined);
    context.layers.push(vector);
    // The engine streams the tiles once the style is known (its source's deepest level)
    this.refresh();
    context.stopWith(vector, () => this.abortAll());
  }

  styled(): Promise<void> {
    return this.loaded;
  }

  /** Gives the vector layer the style layers it draws, as the engine works them out: the style's that `layers` keeps,
   * then the application's own of the same source. Whether one is drawn with a pattern. A failure (`layers` or
   * `streets`, the application's functions) is reported here */
  private sendStyle(loaded: EngineStyle, options: VectorsOptions): boolean {
    try {
      return this.setStyle(loaded, options);
    } catch (error) {
      console.warn("isard: a vector layer's style", error);
      throw error;
    }
  }

  private setStyle(
    { style, engineStyle, tiles, maxzoom }: EngineStyle,
    { layers: keep = () => true, extraLayers = [], streets, roofs = 'data' }: VectorsOptions,
  ): boolean {
    const { places, patterns } = engineStyle.drawnLayers(keptLayers(style.layers, keep), JSON.stringify(extraLayers));
    const all = [...style.layers, ...extraLayers];
    const layers = Array.from(places).flatMap((place) => all[place] ?? []);
    // Their lines glowing at night by `streets`, else the engine's streets
    const lit = streets ? keptLayers(layers, streets) : new Uint8Array();

    this.vector.setVectorStyle({ layers, lit, tiles, maxzoom, roofs });

    return patterns;
  }

  /** The style's `raster` layers among `layers` (a hillshade, an ortho mixed with its vectors: `StyleRasters`) as
   * raster layers of the map under the vector layer, its companions (moved, hidden and removed with it), each at its
   * `raster-opacity` at the camera's zoom; the backgrounds before them drawn under them by the vector layer */
  private addRasters(layers: StyleLayer[], sources: LoadedStyle['rasters']): void {
    const { context, vector } = this;

    if (!layers.some((l) => l.type === 'raster') || context.destroyed() || !context.map.hasLayer(vector)) return;

    // The other layers by their type alone
    const given = layers.map((l) => (l.type === 'raster' ? l : { type: l.type }));
    // Read by the engine, which loaded the style: no module more is compiled
    const { StyleRasters } = loadedEngine();
    const styled = new StyleRasters(JSON.stringify(given), Object.keys(sources));
    const rasters = styled.sources().flatMap((name) => sources[name] ?? []);

    warnOfUnsupported(styled.unsupported());

    if (rasters.length === 0) {
      styled.free();

      return;
    }

    /** The map's layer of each raster layer of the style, once the zoom has shown it: one its zoom range hides (a
     * hillshade under a city) loads no tile, as MapLibre's */
    const shown: (RasterLayer | undefined)[] = rasters.map(() => undefined);
    const show = () => {
      const opacities = styled.opacities(context.map.getCamera().zoom);

      rasters.forEach((source, i) => {
        const opacity = opacities[i] ?? 0;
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

    vector.setUnder(styled.under());
    context.stopWith(vector, () => {
      follow();
      styled.free();
    });
  }

  refresh(): void {
    // Once the engine has the style: without it, it would ask for tiles no task can prepare
    this.loaded
      .then(() => this.context.ready)
      .then(({ maxzoom }) => {
        if (this.context.destroyed()) return;
        this.vector.setLoading({
          maxzoom,
          reach: this.context.map.quality.reach,
          tasks: this.tasks,
          abortAll: () => this.abortAll(),
        });
      })
      // Reported where `loaded` fails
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

  /** Where 3D buildings stand over the source tile of key `source` (none known: the style's buildings kept) */
  private async coveredOver(source: bigint | undefined): Promise<{ covered?: Float64Array<ArrayBuffer> }> {
    if (!this.buildings || source === undefined) return {};

    // The tile in the Web Mercator square: its west and north edges, then its east and south ones
    const [west = 0, north = 0, east = 1, south = 1] = loadedEngine().tileKeyBounds(source);
    const covered = await this.buildings
      .coverage([longitude(west), latitude(south), longitude(east), latitude(north)])
      .catch(() => undefined);

    return covered?.length ? { covered: Float64Array.from(covered) } : {};
  }

  /** Task `id` run on the worker of its source tile (`source`: its key, the task's affinity), its result handed to the
   * engine; a failure told to the engine, which asks for the tile again after a pause */
  private async run(
    id: number,
    input: Uint8Array<ArrayBuffer>,
    source: bigint | undefined,
    urgent: boolean,
  ): Promise<void> {
    const controller = new AbortController();

    this.inFlight.set(id, controller);
    try {
      const covered = await this.coveredOver(source);

      const result = await this.context
        .runTileTask(
          {
            task: 'vectors',
            key: this.key,
            input,
            // 'low' for the others: a browser that gives `fetch` one priority for 'high' and 'auto' (Chrome) would hand
            // its connections to the tiles in any order, a tile far away before the ones at the screen's center
            priority: urgent ? 'high' : 'low',
            ...covered,
          },
          controller.signal,
          source,
        )
        .catch((error: unknown) => {
          const cancelled = error instanceof DOMException && error.name === 'AbortError';

          if (!cancelled && !failureReported) console.warn(`${String(error)} (the next failed tiles not reported)`);
          failureReported ||= !cancelled;

          return undefined;
        });

      // Its patterns' images given to the engine before it (as MapLibre's tiles wait for the images they show); a tile
      // without patterns does not wait for the sprites
      if (result?.task === 'vectors' && result.attached.length > 0) await this.sprites;
      if (controller.signal.aborted) return;
      if (result?.task !== 'vectors') {
        this.vector.tileFailed(id);

        return;
      }
      const { engine } = this.context.map;
      const vectors = { packed: result.words, patterns: result.attached };

      this.vector.setTile(id, vectors, patternPlaces(vectors.patterns, engine, this.context.iconPrefix));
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
