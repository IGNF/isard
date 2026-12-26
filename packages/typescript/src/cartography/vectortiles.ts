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
 * The layers are made in `vectortiles/` (one module each), from what they use of the instance
 * (`VectorTilesContext`); the style's loading is in `vectortiles/style.ts`.
 */

import { ExtrusionLayerBase } from '../city/extrusions.ts';
import type { ModelLayer } from '../city/models.api.ts';
import { newLayerKey, type TaskPool } from '../decoding/task-pool.ts';
import type { TaskAsked } from '../decoding/tasks.ts';
import type { Layer } from '../layers/layers.ts';
import type { GeoMap } from '../map.ts';
import { flatExtrusion, type Style, type StyleLayer } from '../style/vectorstyle.ts';
import { GLYPHS_URL } from './glyphs.ts';
import { type LoadedSprite, loadSprites, spriteSources } from './icons.ts';
import type { SymbolLayer } from './symbols.api.ts';
import { VectorLayer, type VectorsOptions } from './vectors.api.ts';
import { VectorLayerBase } from './vectors.ts';
import { VectorLayerCompanions } from './vectortiles/companions.ts';
import type { PlacementLayers, VectorTilesContext } from './vectortiles/context.ts';
import {
  type FurnitureOptions,
  furniture,
  type LampsOptions,
  lamps,
  type TreesOptions,
  trees,
} from './vectortiles/models.ts';
import type { TileRequests } from './vectortiles/requests.ts';
import { type LoadedStyle, loadVectorStyle } from './vectortiles/style.ts';
import { OPENFREEMAP_STYLES, PLAN_STYLES, styleAttribution, VECTOR_BASEMAPS } from './vectortiles/styles.api.ts';

/** Milliseconds between two updates of the tiles of a layer while the camera moves */
const VECTOR_MOVE_REFRESH_MS = 250;

// The names the package and its tests import from here, now made in `vectortiles/`
export { OPENFREEMAP_STYLES, PLAN_STYLES, styleAttribution, VECTOR_BASEMAPS };

/** The options of `VectorTiles.labels` */
export interface LabelsOptions {
  /** The style's symbol layers shown (default: all) */
  layers?: (layer: StyleLayer) => boolean;
  /** Hidden by the solids before them (the buildings, the trees, the models) and lifted onto the roofs (default: when
   * these tiles raise buildings; `true` for buildings raised by others, a `<VectorGeometry>` of the same style) */
  occluded?: boolean;
}

/** Whether a layer of the basemap raises its buildings: its extrusions, or a style layer `fill-extrusion` of its
 * vectors shown */
const raisesBuildings = (layer: Layer): boolean =>
  layer instanceof ExtrusionLayerBase ||
  (layer instanceof VectorLayerBase &&
    layer.getStyle().layers.some((l) => l.type === 'fill-extrusion' && l.layout?.visibility !== 'none'));

export interface VectorTilesOptions {
  /** A style URL or object (default OpenFreeMap's Positron) */
  style?: string | Style;
  /** Workers preparing the tiles (default cores - 1, 1 to 4). The vector tiles of a map share its workers (and the
   * source tiles they keep); another count gives these tiles workers of their own */
  workers?: number;
  /** Credits of the tiles, shown while its vector layers are on the map (default: OpenFreeMap's for its styles, the
   * IGN's for PLAN.IGN's) */
  attribution?: string;
  /** @internal The style's `fill-extrusion` layers drawn as flat fills in their color (`flatExtrusion`): the map's
   * basemap, a backdrop */
  flatBuildings?: boolean;
}

export class VectorTiles {
  /** The pool its tasks run on */
  private readonly pool: TaskPool;
  /** The pool is this instance's own (a worker count other than the map's): stopped with it */
  private readonly ownPool: boolean;
  /** Its name among the page's `VectorTiles`: the prefix of its sprites' images among the map's icons */
  private readonly namespace = `v${newLayerKey()}`;
  private destroyed = false;
  /** The states of its layers the pool's workers hold, forgotten there on destroy */
  private readonly layerStates: { task: 'vectors' | 'place'; key: number }[] = [];
  private readonly cleanup: (() => void)[] = [];
  /** Credits of its vector layers */
  private readonly attribution: string | undefined;
  /** Its layers, removed with it */
  private readonly layers: Layer[] = [];
  /** What its layers made in `vectortiles/` use of it */
  private readonly context: VectorTilesContext;
  /** The style once loaded, with its source resolved */
  readonly ready: Promise<LoadedStyle>;

  /**
   * Its workers are the map's (shared by every `VectorTiles` of the map, a source tile kept once for all of them),
   * unless `workers` asks for another count than the map's: then it has workers of its own. Its style is
   * loaded by the engine (`loadStyle`, given by the SDK's tests, which have no engine)
   */
  constructor(
    private readonly map: GeoMap,
    options: VectorTilesOptions = {},
    loadStyle: (style: string | Style) => Promise<LoadedStyle> = loadVectorStyle,
  ) {
    const { pool, own } = map.vectorTasks(options.workers);

    this.pool = pool;
    this.ownPool = own;
    // The workers start and load the vector tiles module while the style downloads, not with the first tile
    pool.startAhead('vectorTiles');

    const style = options.style ?? OPENFREEMAP_STYLES.positron;

    this.attribution = options.attribution ?? styleAttribution(style);
    this.ready = options.flatBuildings
      ? loadStyle(style).then((loaded) => ({
          ...loaded,
          style: { ...loaded.style, layers: loaded.style.layers.map(flatExtrusion) },
        }))
      : loadStyle(style);
    // Reported once here; `ready`, the raster tiles and the labels fail with it
    this.ready.catch((error: unknown) => {
      if (!this.destroyed) console.warn('isard: vector tiles', error);
    });
    this.context = {
      map,
      ready: this.ready,
      layers: this.layers,
      cleanup: this.cleanup,
      iconPrefix: this.iconPrefix,
      destroyed: () => this.destroyed,
      newLayerKey: (task) => {
        const key = newLayerKey();

        this.layerStates.push({ task, key });

        return key;
      },
      broadcastLayerState: (task, key, version, state) => {
        if (!this.destroyed) this.pool.broadcast(task, version, state, key);
      },
      runTileTask: (asked, signal, affinity) => this.runTileTask(asked, signal, affinity),
      broadcastPlacementLayers: (select) => this.broadcastPlacementLayers(select),
      loadSprites: (sprite) => this.loadSprites(sprite),
      addSprites: () => this.addSprites(),
      followView: (layer, update, requests, moving) => {
        this.followView(layer, update, requests, moving);
      },
      stopWith: (layer, stop) => {
        this.stopWith(layer, stop);
      },
    };
  }

  /** The style's sprites (their JSON and their images), loaded once, for the fill patterns and the icons */
  private sprites: Promise<LoadedSprite[]> | undefined;

  /** The style's sprites, kept once all of them came: one that failed is asked for again by the next layer */
  private loadSprites(sprite: Style['sprite']): Promise<LoadedSprite[]> {
    if (this.sprites) return this.sprites;

    const wanted = spriteSources(sprite).length;
    const loading: Promise<LoadedSprite[]> = loadSprites(sprite)
      .catch(() => [])
      .then((loaded) => {
        if (loaded.length < wanted && this.sprites === loading) {
          console.warn(
            `isard: ${wanted - loaded.length} of the style's sprites not loaded, its icons and patterns missing`,
          );
          this.sprites = undefined;
        }

        return loaded;
      });

    this.sprites = loading;

    return loading;
  }

  /** The style's sprites added to the map's icons, once */
  private spritesAdded: Promise<void> | undefined;

  /** The style's sprites given to the map's icons (under `iconPrefix`), once: the engine cuts the labels' icons and
   * the fills' patterns from them */
  private addSprites(): Promise<void> {
    this.spritesAdded ??= this.ready.then(async ({ style }) => {
      if (!style.sprite) return;
      (await this.loadSprites(style.sprite)).forEach((sprite) => {
        if (!this.destroyed) this.map.icons.addSprite(this.iconPrefix, sprite);
      });
    });

    return this.spritesAdded;
  }

  /** Prefix of the names of its sprites' images among the map's icons */
  private get iconPrefix(): string {
    return `${this.namespace}/`;
  }

  /** A task of one of its layers' tiles, on the worker of its source tile, counted among what the map is loading */
  private runTileTask(asked: TaskAsked, signal: AbortSignal, affinity: bigint | undefined) {
    if (this.destroyed) return Promise.reject(new DOMException('isard: vector tiles destroyed', 'AbortError'));

    return this.map.track(this.pool.run(asked, signal, { affinity }));
  }

  /** Tells the workers the style layers `select` keeps and their source, for the tasks placing things on them */
  private async broadcastPlacementLayers(select: (layer: StyleLayer) => boolean): Promise<PlacementLayers> {
    const { style, tiles, maxzoom } = await this.ready;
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
    return trees(this.context, options);
  }

  /**
   * Street lamps along the style's streets (the road line layers, or those `layers` keeps) as 3D models, from street
   * level (`minZoom`, default 16): the workers place them `spacing` metres apart (default 30) along each street, every
   * other one on its other side, as far from its middle as its class says; their heads lit at night (`light`). All of
   * them near the ground under the camera, fewer and fewer away from it, at most `maxInstances` drawn (default 15000).
   */
  lamps(options: LampsOptions = {}): ModelLayer {
    return lamps(this.context, options);
  }

  /**
   * The street furniture as 3D models, from OpenMapTiles' points of interest of the street: bus shelters at the bus
   * stops, waste baskets, post boxes, drinking fountains (Wallace's in Paris), bicycle racks, each facing its street;
   * benches along the pedestrian streets and the paths of the parks and gardens. Placed by the workers, one instanced
   * draw a kind, all of them near the camera and fewer away from it. The layer returned holds the other kinds' (its
   * `companions`); removed with it
   */
  furniture(options: FurnitureOptions = {}): ModelLayer {
    return furniture(this.context, options);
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
    return this.map.placeLayer(new VectorLayer(this.map, this, options), options.before, this.attribution);
  }

  /** @internal What it does for vector layer `layer` until the slices of 3D Tiles and labels */
  vectorCompanions(layer: VectorLayerBase, options: VectorsOptions): VectorLayerCompanions {
    return new VectorLayerCompanions(this.context, layer, options);
  }

  /**
   * A symbol layer with the labels of the style's symbol layers (or those `layers` keeps): the labels of the style's
   * vector tiles the engine streams for the view (as MapLibre's symbol layers follow their source's tiles: coarser
   * tiles far away in a tilted view, with the few labels of their lower zoom; past the source's deepest level, cut from
   * its tiles there), the higher style layers placed first. It stays above the layers added after it unless one is
   * moved over it. The tiles of a `vectors()` layer of these tiles already on the map bring them, each tile cut once
   * for both; else a layer of tiles of their own does.
   */
  labels(options: LabelsOptions = {}): SymbolLayer {
    const { map, context } = this;
    const { layers = () => true } = options;
    const symbols = map.addSymbols({ data: [] });

    map.keepOnTop(symbols);
    context.layers.push(symbols);

    // Its icons from its sprites, given to the engine before its labels; with the buildings: a label in one
    // stands on its roof
    const ready = context.ready.then(async ({ style }) => {
      const icons = style.layers.some((l) => l.type === 'symbol' && l.layout?.['icon-image'] !== undefined);
      const sprites = icons ? await context.loadSprites(style.sprite) : [];

      if (icons) await context.addSprites();

      return {
        glyphs: style.glyphs ?? GLYPHS_URL,
        layers: style.layers.filter((l) => (l.type === 'symbol' && layers(l)) || l.type === 'fill-extrusion'),
        sprites: sprites.map(({ id, index }) => ({ id, index })),
      };
    });

    // Reported by the style's `ready`
    ready.catch(() => undefined);

    /** A vector layer of these tiles already on the map, drawing their fills and lines: its tiles bring the labels too,
     * each tile requested and cut once for both (as MapLibre's layers share their source's tiles) */
    const host = context.layers.find(
      (l): l is VectorLayerBase => l instanceof VectorLayerBase && !l.worksFor && !l.labelled && map.hasLayer(l),
    );
    /** The host has its labels (or will not): its tiles never waited for them, their fills and lines drawn while the
     * labels' sprites load (as MapLibre's tiles are asked before the sprite is in) */
    const given = () => {
      if (host) host.labelsComing = false;
    };

    if (host) host.labelsComing = true;

    /** The engine's vector tile layer whose tiles bring the labels: the host, or else one of their own, drawing none of
     * the style's layers */
    let tiles: VectorLayerBase | undefined;
    /** Whether the labels stand on the roofs, as last sent */
    let roofs: boolean | undefined;
    /** The labels' style sent to the engine, again when the basemap's buildings are raised or no longer (its tiles then
     * labelled again, on the roofs or on the ground) */
    const follow = async () => {
      const style = await ready;
      const others = context.layers.filter((l) => l !== symbols && l.worksFor !== symbols);

      // Its vectors' style layers known first
      await Promise.all(others.map((l) => (l instanceof VectorLayerBase ? l.styled : undefined)));

      const raised = options.occluded ?? others.some(raisesBuildings);

      if (context.destroyed() || raised === roofs) return;
      roofs = raised;
      symbols.setStyle({ occluded: raised });
      if (!tiles && host && map.hasLayer(host)) {
        tiles = host;
      } else if (!tiles) {
        tiles = this.vectors({ layers: () => false });
        tiles.worksFor = symbols;
      }
      tiles.setLabels(JSON.stringify({ ...style, roofs: raised }), symbols, context.iconPrefix);
    };
    // The map not idle before its labels are given to its tiles (as MapLibre's waits for the style's sprite)
    const refresh = () => {
      map
        .track(follow())
        .catch(() => undefined)
        .finally(given);
    };
    const off = map.on('moveend', refresh);

    // The host removed, the labels keep: tiles of their own
    host?.whenRemoved.push(() => {
      given();
      if (tiles !== host) return;
      tiles = undefined;
      roofs = undefined;
      if (map.hasLayer(symbols)) refresh();
    });
    context.stopWith(symbols, () => {
      off();
      given();
      if (tiles === host) host?.dropLabels();
      else if (tiles && map.hasLayer(tiles)) tiles.remove();
    });
    refresh();

    return symbols;
  }

  /**
   * Makes a layer's tiles follow the view: `update` now and where the camera stops (`moveend`), `moving` every
   * `VECTOR_MOVE_REFRESH_MS` while it moves, and again after a pause when tiles failed; the `requests` aborted when
   * destroyed or the layer removed
   */
  private followView(
    layer: Layer,
    update: () => Promise<unknown>,
    requests: TileRequests,
    moving: () => unknown,
  ): void {
    const refresh = () => {
      update().catch(() => undefined);
    };
    const pace = { timer: 0 };
    const follow = () => {
      if (pace.timer) return;
      pace.timer = window.setTimeout(() => {
        pace.timer = 0;
        Promise.resolve(moving()).catch(() => undefined);
      }, VECTOR_MOVE_REFRESH_MS);
    };
    const [offMove, offEnd] = [this.map.on('move', follow), this.map.on('moveend', refresh)];

    requests.retryWith(refresh);

    this.stopWith(layer, () => {
      offMove();
      offEnd();
      clearTimeout(pace.timer);
      requests.abortAll();
    });
    refresh();
  }

  /** Calls `stop` when destroyed or once `layer` is removed, whichever comes first */
  private stopWith(layer: Layer, stop: () => void): void {
    const once = { done: false };
    const stopOnce = () => {
      if (once.done) return;
      once.done = true;
      stop();
    };

    this.cleanup.push(stopOnce);
    layer.whenRemoved.push(stopOnce);
  }

  /** Removes its layers from the map (those still there) and stops its workers' work */
  remove(): void {
    if (this.destroyed) return;
    this.destroyed = true;
    this.cleanup.forEach((off) => {
      off();
    });
    this.cleanup.length = 0;
    this.layers.forEach((layer) => {
      if (this.map.hasLayer(layer)) layer.remove();
    });
    this.layers.length = 0;
    this.map.dropVectorTiles(this);
    // The page's copy of the sprites (the workers have theirs), and their icons
    this.sprites
      ?.then((sprites) => {
        sprites.forEach((sprite) => {
          sprite.image.close();
        });
        this.map.icons.removeSprites(this.iconPrefix);
      })
      .catch(() => undefined);
    this.layerStates.forEach(({ task, key }) => {
      this.pool.forgetLayerState(task, key);
    });
    this.layerStates.length = 0;
    if (this.ownPool) this.pool.destroy();
  }
}
