/**
 * Vector basemaps from a MapLibre style (OpenFreeMap's Positron by default): the fills, lines and buildings of the
 * style drawn as geometry by the engine (`vectors`), over the relief into the ground's pages; and the labels of the
 * style's symbol layers in a symbol layer of their own, kept above the application's layers (as MapLibre's
 * `beforeId: firstSymbol` does), their tiles streamed by the engine from the style's vector source, listed and shaped
 * by the workers once per tile, joined and placed by the engine.
 *
 * Any subset of the style can be drawn on its own layer (`vectors({ layers })`), at its own place in the stack:
 * rivers from the basemap's data over a flood layer, for instance, restyled with `extraLayers`.
 *
 * A style is loaded by the engine (`isard_layers::maplibre_style::load`: its vector source resolved, its TileJSON
 * fetched, its raster sources) with the archived sources it names read here (PMTiles, MBTiles); the known styles and
 * their credits are in `generated/cartography/vectortiles/styles.ts`, made from
 * `crates/domain/layers/data/vector-styles.json`. The layers are made in `vectortiles/` (one module each), from what
 * they use of the instance (`VectorTilesContext`).
 */

import { newLayerKey, type TaskPool } from '../decoding/task-pool.ts';
import type { TaskAsked, TaskResult } from '../decoding/tasks.ts';
import { engineBindings } from '../engine-loader.ts';
import type { SymbolLayer } from '../generated/cartography/symbols.ts';
import { VectorLayer, type VectorsOptions } from '../generated/cartography/vectors.ts';
import {
  OPENFREEMAP_STYLES,
  PLAN_STYLES,
  styleAttribution,
  VECTOR_BASEMAPS,
} from '../generated/cartography/vectortiles/styles.ts';
import type { ModelLayer } from '../generated/city/models.ts';
import type {
  FurnitureOptions,
  LabelsOptions,
  LampsOptions,
  TreesOptions,
  VectorTilesOptions,
} from '../generated/types.ts';
import type { LoadedVectorStyle } from '../generated/wasm/isard_webgpu.js';
import type { Layer } from '../layers/layers.ts';
import type { GeoMap } from '../map.ts';
import { isStyle, type RasterSource, type Style, type StyleLayer } from '../style/style.ts';
import { archiveDescription, archiveUrl } from './archives.ts';
import { decodeSheet } from './icons.ts';
import { VectorLayerBase, VectorLayerCompanions } from './vectors.ts';
import { BasemapLabels } from './vectortiles/labels.ts';
import { furniture, lamps, trees } from './vectortiles/models.ts';

// The names the package and its tests import from here, now made in `vectortiles/`
export { OPENFREEMAP_STYLES, PLAN_STYLES, styleAttribution, VECTOR_BASEMAPS };

/** A style loaded: its layers of its vector source (and of its raster sources), the source's tiles and deepest level */
export interface LoadedStyle {
  style: Style;
  tiles: string;
  maxzoom: number;
  rasters: Record<string, RasterSource>;
}

/** A style loaded, with the engine's own copy of it, which says what its layers and its labels draw and loads its
 * sprites; freed with its `VectorTiles` */
export interface EngineStyle extends LoadedStyle {
  engineStyle: LoadedVectorStyle;
}

/** The style layers things are placed on and their source, as the workers were told them under `key` */
export interface PlacementLayers {
  key: number;
  maxzoom: number;
  layers: StyleLayer[];
}

/** What the layers of a `VectorTiles` (`vectortiles/`, `vectors.ts`) use of it, its own fields staying private: made in
 * its constructor */
export interface VectorTilesContext {
  readonly map: GeoMap;
  /** The style once loaded, with its source resolved. Its `engineStyle` is freed once `destroyed`: checked before each
   * use */
  readonly ready: Promise<EngineStyle>;
  /** Its layers, removed with it: a layer made is added to them */
  readonly layers: Set<Layer>;
  /** Its labels: told (`refresh`) when one of its vector layers raises buildings, no longer does, or is removed */
  readonly labels: Set<BasemapLabels>;
  /** Prefix of the names of its sprites' images among the map's icons */
  readonly iconPrefix: string;
  /** Whether it was destroyed */
  destroyed(): boolean;
  /** A new key for the state of one of its layers (a vector layer's style under `'vectors'`), which the workers
   * forget with `forgetLayerKey` or when it is destroyed */
  newLayerKey(task: 'vectors' | 'place'): number;
  /** The layer of this key is gone: the workers let go of its state */
  forgetLayerKey(key: number): void;
  /** The state the tasks named `task` of the layer of key `key` read from now on, sent to every worker of its pool */
  broadcastLayerState(task: 'vectors' | 'place', key: number, version: number, state: Uint8Array<ArrayBuffer>): void;
  /** A task run on the worker of its source tile (`affinity`: the tile's key, as the engine gives it); rejects with an
   * `AbortError` once `signal` cancels it. Its caller counts it among what the map is loading (`GeoMap.track`) from the
   * moment the engine starts it: what it waits for first is loading too */
  runTileTask(asked: TaskAsked, signal: AbortSignal, affinity: bigint | undefined): Promise<TaskResult>;
  /** Tells the workers the style layers `select` keeps and their source, for the tasks placing things on them */
  broadcastPlacementLayers(select: (layer: StyleLayer) => boolean): Promise<PlacementLayers>;
  /** The style's sprites loaded and given to the map's icons (under `iconPrefix`), once: the engine cuts the labels'
   * icons and the fills' patterns from them */
  addSprites(): Promise<void>;
  /** `work` counted among what the map is loading (`GeoMap.track`), until it is done or this is destroyed */
  trackUntilRemoved<T>(work: Promise<T>): Promise<T>;
  /** Calls `stop` when it is destroyed or the layer removed, once */
  stopWith(layer: Layer, stop: () => void): void;
}

/**
 * An archived source's tiles and deepest level: a `pmtiles://` archive (its `url`, or a `tiles` template) read for its
 * header (by the archives module, `archives.ts`), its tiles then named `pmtiles://<absolute archive URL>/{z}/{x}/{y}`
 * for the workers; an `mbtiles://` file likewise, its deepest level from its metadata or its tiles; undefined for a
 * source not in an archive. The rest of the style is loaded by the engine (`loadVectorStyle`)
 */
const archiveTiles = async (given: string): Promise<{ tiles: string; maxzoom?: number } | undefined> => {
  const file = archiveUrl(given.replace(/\/\{z\}\/\{x\}\/\{y\}$/, ''));

  if (!file) return undefined;

  const { maxZoom } = await archiveDescription(file);

  return { tiles: `${file}/{z}/{x}/{y}`, maxzoom: maxZoom };
};

/** What the engine's copy of a style says */
const readStyle = (engineStyle: LoadedVectorStyle): LoadedStyle => {
  const { style: text, tiles, maxzoom, rasters } = engineStyle.read();
  const style: unknown = JSON.parse(text);

  // The engine keeps the style's own shape: a failure here is the engine's
  if (!isStyle(style)) throw new Error('isard: the engine loaded a style that is not one');

  return {
    style,
    tiles,
    maxzoom,
    rasters: Object.fromEntries(rasters.map(({ name, ...raster }) => [name, raster])),
  };
};

/** A style (its URL, or the style itself) loaded by the engine, with its first vector source resolved and its raster
 * sources; its buildings drawn as flat fills when `flatBuildings`. The application's style object stays as it is */
export const loadVectorStyle = async (input: string | Style, flatBuildings: boolean): Promise<EngineStyle> => {
  const { loadVectorStyle: load } = await engineBindings();
  const engineStyle =
    typeof input === 'string'
      ? await load(input, undefined, archiveTiles, flatBuildings)
      : await load(undefined, JSON.stringify(input), archiveTiles, flatBuildings);

  try {
    return { ...readStyle(engineStyle), engineStyle };
  } catch (error) {
    engineStyle.free();
    throw error;
  }
};

export class VectorTiles {
  /** The pool its tasks run on */
  private readonly pool: TaskPool;
  /** The pool is this instance's own (a worker count other than the map's): stopped with it */
  private readonly ownPool: boolean;
  /** Its name among the page's `VectorTiles`: the prefix of its sprites' images among the map's icons */
  private readonly namespace = `v${newLayerKey()}`;
  private destroyed = false;
  /** The states of its layers the pool's workers hold, forgotten there on destroy */
  private readonly layerStates = new Map<number, 'vectors' | 'place'>();
  private readonly cleanup = new Set<() => void>();
  /** Credits of its vector layers */
  private readonly attribution: string | undefined;
  /** Its layers, removed with it */
  private readonly layers = new Set<Layer>();
  /** Its layers are shown (`setVisible`), those it makes later too */
  private visible: boolean;
  /** What its layers made in `vectortiles/` use of it */
  private readonly context: VectorTilesContext;
  /** The style once loaded, with its source resolved */
  readonly ready: Promise<LoadedStyle>;

  /**
   * Its workers are the map's (shared by every `VectorTiles` of the map, a source tile kept once for all of them),
   * unless `workers` asks for another count than the map's: then it has workers of its own. Its style is
   * loaded by the engine
   */
  constructor(
    private readonly map: GeoMap,
    options: VectorTilesOptions = {},
  ) {
    const { pool, own } = map.vectorTasks(options.workers);

    this.visible = options.visible ?? true;
    this.pool = pool;
    this.ownPool = own;
    // The workers start and load the vector tiles module while the style downloads, not with the first tile
    pool.loadVectorTilesAhead();

    const style = options.style ?? OPENFREEMAP_STYLES.positron;

    this.attribution = options.attribution ?? styleAttribution(style);

    // The map is not idle while it downloads: the engine, without a style, asks for no tile yet
    const loaded = this.trackUntilRemoved(loadVectorStyle(style, options.flatBuildings ?? false));

    this.ready = loaded.then(({ engineStyle: _, ...said }) => said);
    // Reported once here; `ready`, the raster tiles and the labels fail with it
    this.ready.catch((error: unknown) => {
      if (this.destroyed) return;
      map.failed(error, { url: typeof style === 'string' ? style : undefined }, (e) =>
        console.warn('isard: vector tiles', e),
      );
    });
    this.context = {
      map,
      ready: loaded,
      layers: this.layers,
      labels: new Set(),
      iconPrefix: this.iconPrefix,
      destroyed: () => this.destroyed,
      newLayerKey: (task) => {
        const key = newLayerKey();

        this.layerStates.set(key, task);

        return key;
      },
      forgetLayerKey: (key) => this.forgetLayerKey(key),
      broadcastLayerState: (task, key, version, state) => {
        if (!this.destroyed) this.pool.broadcast(task, version, state, key);
      },
      runTileTask: (asked, signal, affinity) => this.runTileTask(asked, signal, affinity),
      broadcastPlacementLayers: (select) => this.broadcastPlacementLayers(select),
      addSprites: () => this.addSprites(),
      trackUntilRemoved: (work) => this.trackUntilRemoved(work),
      stopWith: (layer, stop) => {
        this.stopWith(layer, stop);
      },
    };
  }

  /** `work` counted among what the map is loading, until it is done or these vector tiles are removed: the download goes
   * on, and the map drawn without them does not wait for it */
  private trackUntilRemoved<T>(work: Promise<T>): Promise<T> {
    const removed = new Promise<void>((resolve) => {
      const done = () => this.cleanup.delete(resolve);

      this.cleanup.add(resolve);
      work.then(done, done);
    });

    void this.map.track(Promise.race([work, removed]));

    return work;
  }

  /** The style's sprites loaded, for the fill patterns and the icons, and given to the map's icons */
  private sprites: Promise<void> | undefined;
  /** One of the sprites failed: they are asked for again by the next layer */
  private spritesMissing = false;

  /** Loads the style's sprites and gives them to the map's icons (under `iconPrefix`), once: the engine cuts the
   * labels' icons and the fills' patterns from them */
  private addSprites(): Promise<void> {
    if (!this.sprites || this.spritesMissing) {
      this.spritesMissing = false;
      this.sprites = this.trackUntilRemoved(this.loadSprites());
    }

    return this.sprites;
  }

  private async loadSprites(): Promise<void> {
    const { engineStyle } = await this.context.ready;

    if (this.destroyed) return;

    const highDensity = typeof devicePixelRatio === 'number' && devicePixelRatio > 1;
    const missing = await engineStyle.loadSprites(highDensity, decodeSheet);

    if (this.destroyed) return;
    if (missing > 0) {
      this.map.failed(
        new Error(`isard: ${missing} of the style's sprites not loaded, its icons and patterns missing`),
        {},
        (e) => console.warn(e.message),
      );
      this.spritesMissing = true;
    }
    this.map.icons.addSprites(this.iconPrefix, engineStyle);
  }

  /** Shows its layers or hides them all, those made later too: hidden, they ask for no new tile. A layer hidden by its
   * own `setVisible` stays hidden when they are shown again. A raster layer masked by their polygons is still masked */
  setVisible(visible: boolean): void {
    this.visible = visible;
    this.layers.forEach((layer) => {
      // The layer of a raster's mask works for that raster, shown or hidden with it alone
      if (!layer.worksFor || this.layers.has(layer.worksFor)) layer.setGroupVisible(visible);
    });
  }

  getVisible(): boolean {
    return this.visible;
  }

  /** A layer just made, hidden with the others if they are, and what is drawn with it */
  private withVisibility<L extends Layer>(layer: L): L {
    layer.group.forEach((made) => {
      if (this.layers.has(made)) made.setGroupVisible(this.visible);
    });

    return layer;
  }

  /** Prefix of the names of its sprites' images among the map's icons */
  private get iconPrefix(): string {
    return `${this.namespace}/`;
  }

  /** A task of one of its layers' tiles, on the worker of its source tile */
  private runTileTask(asked: TaskAsked, signal: AbortSignal, affinity: bigint | undefined) {
    if (this.destroyed) return Promise.reject(new DOMException('isard: vector tiles destroyed', 'AbortError'));

    return this.pool.run(asked, signal, { affinity });
  }

  /** Tells the workers the style layers `select` keeps and their source, for the tasks placing things on them */
  private async broadcastPlacementLayers(select: (layer: StyleLayer) => boolean): Promise<PlacementLayers> {
    const { style, tiles, maxzoom } = await this.context.ready;
    const layers = style.layers.filter(select);

    if (this.destroyed) throw new DOMException('isard: vector tiles destroyed', 'AbortError');

    const key = this.context.newLayerKey('place');

    this.pool.broadcast('place', 1, new TextEncoder().encode(JSON.stringify({ tiles, layers })), key);

    return { key, maxzoom, layers };
  }

  /**
   * Trees on the style's woods, forests and grass (or the fill layers `layers` keeps) as 3D models, from street level
   * (`minZoom`, default 15): the workers scatter them over the polygons of the vector tiles around the view, `spacing`
   * metres apart (by style layer: 9 in woods, 25 on grass, by default) on a jittered grid, the same trees whenever a
   * tile comes back; the engine draws them all in one instanced draw, on the relief. A low-poly tree by default (its
   * `colors`), or your own glTF (`url`, `data`, about 10 metres high, standing on its origin). Dense around the
   * view's center, fewer and fewer away from it (as the camera moves too), at most `maxInstances` drawn (default
   * 25000); at most `maxTiles` tiles (default 9) and `maxTrees` trees in each (default 30000).
   */
  trees(options: TreesOptions = {}): ModelLayer {
    return this.withVisibility(trees(this.context, options));
  }

  /**
   * Street lamps along the style's streets (the road line layers, or those `layers` keeps) as 3D models, from street
   * level (`minZoom`, default 16): the workers place them `spacing` metres apart (default 30) along each street, every
   * other one on its other side, as far from its middle as its class says; their heads lit at night (`light`). All of
   * them near the ground under the camera, fewer and fewer away from it, at most `maxInstances` drawn (default 15000).
   */
  lamps(options: LampsOptions = {}): ModelLayer {
    return this.withVisibility(lamps(this.context, options));
  }

  /**
   * The street furniture as 3D models, from OpenMapTiles' points of interest of the street: bus shelters at the bus
   * stops, waste baskets, post boxes, drinking fountains (Wallace's in Paris), bicycle racks, each facing its street;
   * benches along the pedestrian streets and the paths of the parks and gardens. Placed by the workers, one instanced
   * draw a kind, all of them near the camera and fewer away from it. The layer returned holds the other kinds' (its
   * `companions`); removed with it
   */
  furniture(options: FurnitureOptions = {}): ModelLayer {
    return this.withVisibility(furniture(this.context, options));
  }

  /**
   * A layer drawing the style's fills, lines and buildings (or those `layers` keeps; backgrounds as fills, the
   * `fill-extrusion` layers raised into buildings by their height and base height) as geometry instead of images: the
   * workers cut the vector tiles in view into polygons and lines, which the engine draws on the globe and the relief,
   * in the style's order, each style layer over its zoom range. Sharp at any zoom
   * and pitch, picked by feature (`pick` gives its properties and style layer), restyled without cutting the tiles
   * again (`setPaintProperty`, `setLayoutProperty`). Its tiles follow the view, while it moves too, coarser far away in a
   * tilted view, and those leaving it stay until the ones replacing them are there; past the source's deepest level,
   * cut again from its tiles down to level 18 (overzoom: their styles those of their level; a filter reading the zoom
   * holds at the whole zoom under the camera's, as MapLibre evaluates it). The fills' outlines are drawn one
   * pixel wide, the lines' ends as their `line-cap` says, their joins as their `line-join` says (and `line-miter-limit`),
   * offset by `line-offset`; the colors follow the camera's zoom; the fills', lines' and buildings' patterns from the
   * style's sprite (the fills' over the relief too; on the globe, their average color there), the circle layers' points
   * as circles facing the screen, the lines' and circles' blur, the fills' and lines' translations. The buildings' roofs (`roofs`)
   * as their data says (`roof:shape`, `roof:height`; flat without, the default), generated from their outline where
   * they have none (`'generated'`), or all flat. Over the relief, its fills and lines are drawn by the engine into the
   * ground's pages, at every quality, its buildings and circles as geometry.
   * At night (`setSun`) the line layers `streets` keeps glow (by default those whose id names
   * a road, not its casing, a railway, a path or a tunnel).
   */
  vectors(options: VectorsOptions = {}): VectorLayer {
    const layer = this.map.placeLayer(new VectorLayer(this.map, this, options), options.before, this.attribution);

    return this.withVisibility(layer);
  }

  /** @internal What it does for vector layer `layer`: its tasks, its 3D buildings, its sprites */
  vectorCompanions(layer: VectorLayerBase, options: VectorsOptions): VectorLayerCompanions {
    return new VectorLayerCompanions(this.context, layer, options);
  }

  /**
   * A symbol layer with the labels of the style's symbol layers (or those `layers` keeps): the labels of the style's
   * vector tiles the engine streams for the view (as MapLibre's symbol layers follow their source's tiles: coarser
   * tiles far away in a tilted view, with the few labels of their lower zoom; past the source's deepest level, cut from
   * its tiles there), the higher style layers placed first. It stays above the layers added after it unless one is
   * moved over it. The tiles of a `vectors()` layer of these tiles already on the map bring them, each tile cut once
   * for both; else a layer of tiles of their own does. They stand on the roofs while these tiles show raised buildings,
   * on the ground otherwise (`occluded`: always one or the other).
   */
  labels(options: LabelsOptions = {}): SymbolLayer {
    const symbols = this.map.addSymbols({ data: [] });

    this.map.keepOnTop(symbols);
    this.context.labels.add(
      new BasemapLabels(this.context, symbols, options, () => this.vectors({ layers: () => false })),
    );

    return this.withVisibility(symbols);
  }

  /** Calls `stop` when destroyed or once `layer` is removed, whichever comes first; a removed layer is kept no longer */
  private stopWith(layer: Layer, stop: () => void): void {
    this.cleanup.add(stop);
    layer.whenRemoved.push(() => {
      layer.group.forEach((l) => {
        this.layers.delete(l);
      });
      if (this.cleanup.delete(stop)) stop();
    });
  }

  /** The state of the layer of this key let go by the workers */
  private forgetLayerKey(key: number): void {
    const task = this.layerStates.get(key);

    if (task) this.pool.forgetLayerState(task, key);
    this.layerStates.delete(key);
  }

  /** @internal Whether it was removed (`remove`) */
  get removed(): boolean {
    return this.destroyed;
  }

  /** @internal Its vector layers on the map, but those that only bring labels: what a description puts in its order */
  get vectorLayers(): Layer[] {
    return [...this.layers].filter((l) => l instanceof VectorLayerBase && !l.worksFor && this.map.hasLayer(l));
  }

  /** Removes its layers from the map (those still there) and stops its workers' work */
  remove(): void {
    if (this.destroyed) return;
    this.destroyed = true;
    this.cleanup.forEach((off) => {
      off();
    });
    this.cleanup.clear();
    // A copy: a layer removed takes itself out of them
    [...this.layers].forEach((layer) => {
      if (this.map.hasLayer(layer)) layer.remove();
    });
    this.layers.clear();
    this.map.dropVectorTiles(this);
    if (this.sprites) this.map.icons.removeSprites(this.iconPrefix);
    // The engine's copy of the style, its sprites with it; a style that did not load is reported by the constructor
    this.context.ready.then(({ engineStyle }) => engineStyle.free()).catch(() => undefined);
    [...this.layerStates.keys()].forEach((key) => {
      this.forgetLayerKey(key);
    });
    if (this.ownPool) this.pool.destroy();
  }
}
