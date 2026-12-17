/**
 * Vector basemaps from a MapLibre style (OpenFreeMap's Positron by default): the fills, lines, circles and raster
 * layers drawn tile by tile in workers into the raster pool, so that they lie on the relief like any basemap and
 * composite with the hillshade in one pass; and the labels of the style's symbol layers in a symbol layer of their own,
 * kept above the application's layers (as MapLibre's `beforeId: firstSymbol` does), their tiles streamed by the engine
 * from the style's vector source, listed and shaped by the workers once per tile, joined and placed by the engine.
 *
 * Any subset of the style can be drawn on its own raster layer (`raster({ layers })`), at its own place in the stack:
 * rivers from the basemap's data over a flood layer, for instance, restyled with `extraLayers`.
 *
 * The layers other than the raster ones are made in `vectortiles/` (one module each), from what they use of the
 * instance (`VectorTilesContext`); the style's loading is in `vectortiles/style.ts`.
 */

import { ExtrusionLayerBase } from '../city/extrusions.ts';
import type { ModelLayer } from '../city/models.api.ts';
import type { BasemapWork, Sprite } from '../decoding/basemap/protocol.ts';
import type { Layer } from '../layers/layers.ts';
import { type BasemapWorkers, rendererKey, tilePriority } from '../map/workerpool.ts';
import type { GeoMap } from '../map.ts';
import type { Style, StyleLayer } from '../style/vectorstyle.ts';
import type { Placement } from '../types.ts';
import { clamp } from '../util/math.ts';
import { GLYPHS_URL } from './glyphs.ts';
import { type LoadedSprite, loadSprites, readPixels, spriteSources } from './icons.ts';
import type { RasterLayer } from './raster.api.ts';
import type { SymbolLayer } from './symbols.api.ts';
import { VectorLayer, type VectorsOptions } from './vectors.api.ts';
import { VectorLayerBase } from './vectors.ts';
import { VectorLayerCompanions } from './vectortiles/companions.ts';
import type { Renderer, VectorTilesContext } from './vectortiles/context.ts';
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

/** The options of `VectorTiles.raster` */
export interface VectorRasterOptions extends Placement {
  /** The style layers drawn (default all but the symbols) */
  layers?: (layer: StyleLayer) => boolean;
  /** Style layers of the same source drawn after them */
  extraLayers?: StyleLayer[];
  /** Texture size of its tiles (512 by default: sharp lines) */
  size?: number;
  opacity?: number;
  minZoom?: number;
  maxZoom?: number;
}

export interface VectorTilesOptions {
  /** A style URL or object (default OpenFreeMap's Positron) */
  style?: string | Style;
  /** Workers drawing the tiles (default cores - 1, 1 to 4). The vector tiles of a map share its workers (and their
   * decoded tiles); another count gives these tiles workers of their own */
  workers?: number;
  /** Where to load the worker from, when a bundler does not resolve the default URL (default the map's
   * `basemapWorkerUrl`); another URL than the map's gives these tiles workers of their own */
  workerUrl?: string | URL;
  /** Credits of the tiles, shown while its raster layers are on the map (default: OpenFreeMap's for its styles, the
   * IGN's for PLAN.IGN's) */
  attribution?: string;
}

export class VectorTiles {
  private readonly pool: BasemapWorkers;
  /** The pool is this instance's own (a worker count or URL other than the map's): stopped with it */
  private readonly ownPool: boolean;
  /** Prefix of its renderer keys in the pool's workers */
  private readonly namespace: string;
  private destroyed = false;
  private keys = 0;
  /** Renderers sent to the workers, dropped on destroy */
  private readonly renderers: string[] = [];
  private readonly cleanup: (() => void)[] = [];
  /** Credits of its raster layers */
  private readonly attribution: string | undefined;
  /** Its raster and label layers, removed with it */
  private readonly layers: Layer[] = [];
  /** What its layers made in `vectortiles/` use of it */
  private readonly context: VectorTilesContext;
  /** The style once loaded, with its source resolved */
  readonly ready: Promise<LoadedStyle>;

  /**
   * Its workers are the map's (shared by every `VectorTiles` of the map, a vector tile decoded once for all of them),
   * unless `workers` or `workerUrl` asks for others than the map's: then it has workers of its own. Its style is
   * loaded by the engine (`loadStyle`, given by the SDK's tests, which have no engine)
   */
  constructor(
    private readonly map: GeoMap,
    options: VectorTilesOptions = {},
    loadStyle: (style: string | Style) => Promise<LoadedStyle> = loadVectorStyle,
  ) {
    const { pool, own } = map.basemapWorkers(options.workers, options.workerUrl);

    this.pool = pool;
    this.ownPool = own;
    this.namespace = pool.namespace();
    // The workers read the tiles, and tessellate those of `vectors()` (the main thread only uploads them), with the
    // vector tiles module
    pool.broadcast({ type: 'vectorTilesModule', url: map.vectorTilesUrl });

    const style = options.style ?? OPENFREEMAP_STYLES.positron;

    this.attribution = options.attribution ?? styleAttribution(style);
    this.ready = loadStyle(style);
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
      drape: (layers, size) => this.rasterLayer({ layers: () => false, extraLayers: layers, size }),
      broadcast: (message) => {
        this.pool.broadcast(message);
      },
      request: (vz, vx, vy, work, signal) => this.request(vz, vx, vy, work, signal),
      taskKey: () => {
        const key = rendererKey(this.namespace, this.keys++);

        this.renderers.push(key);

        return key;
      },
      renderer: (select, extra, again) => this.renderer(select, extra, { again }),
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

  /** The style's sprites among the map's icons (under `iconPrefix`), added once: the labels' icons, the fills'
   * patterns */
  private addSprites(): Promise<void> {
    this.spritesAdded ??= this.ready.then(async ({ style }) => {
      if (!style.sprite) return;
      (await this.loadSprites(style.sprite)).forEach((sprite) => {
        if (!this.destroyed) this.map.icons.addSprite(this.iconPrefix, sprite.icons, () => readPixels(sprite.image));
      });
    });

    return this.spritesAdded;
  }

  /** Prefix of the names of its sprites' images among the map's icons */
  private get iconPrefix(): string {
    return `${this.namespace}/`;
  }

  private request(vz: number, vx: number, vy: number, work: BasemapWork, signal?: AbortSignal) {
    if (this.destroyed) return Promise.reject(new DOMException('isard: vector tiles destroyed', 'AbortError'));

    return this.map.track(this.pool.request(this.pool.worker(vz, vx, vy), work, this, signal));
  }

  /** Sends a renderer of these layers to every worker (`again`: under that key, restyled), with the style's sprites if
   * it `draws` the tiles into images with patterns (the raster path: the others take their images in the page) */
  /**
   * @internal Images of the map's tiles drawn by the workers from these vector tiles: the style's layers `drawn` and
   * `extraLayers` (of its source) after them, `size` pixels a side; a tile past the source's deepest level drawn from
   * its tile of that level. With `styleZoom`, the style evaluated at that zoom whatever the tile's level (its widths
   * scaled to the tile), as MapLibre styles every tile at the view's zoom; else at the tile's own
   */
  tileLoader(
    drawn: (layer: StyleLayer) => boolean,
    extraLayers: StyleLayer[],
    size: number,
    styleZoom?: () => number,
  ): (z: number, x: number, y: number, signal: AbortSignal) => Promise<ImageBitmap | null> {
    const renderer = this.renderer(drawn, extraLayers, { draws: true });

    // Its failure is reported by `ready` and each tile
    renderer.catch(() => undefined);

    return async (z, x, y, signal) => {
      const { key, maxzoom } = await renderer;
      // The vector tile it is drawn from (see the worker)
      const vz = clamp(z - 1, 0, maxzoom);
      const shift = z - vz;
      const priority = tilePriority(z, x, y, this.map.getCamera());
      const response = await this.request(
        vz,
        x >> shift,
        y >> shift,
        { type: 'render', key, z, x, y, size, priority, ...(styleZoom ? { zoom: styleZoom() } : {}) },
        signal,
      );

      return 'image' in response ? response.image : null;
    };
  }

  private async renderer(
    select: (layer: StyleLayer) => boolean,
    extra: StyleLayer[],
    { again, draws = false }: { again?: string | undefined; draws?: boolean } = {},
  ): Promise<Renderer> {
    const { style, tiles, maxzoom, rasters } = await this.ready;
    const key = again ?? rendererKey(this.namespace, this.keys++);
    const layers = [...style.layers.filter(select), ...extra];
    const patterns = draws && layers.some((l) => l.paint?.['fill-pattern'] !== undefined);
    // The images are downloaded once, copied to each worker
    const sprites: Sprite[] = patterns && style.sprite ? await this.loadSprites(style.sprite) : [];

    if (this.destroyed) throw new DOMException('isard: vector tiles destroyed', 'AbortError');
    this.pool.broadcast({
      type: 'init',
      key,
      tiles,
      maxzoom,
      layers,
      rasters,
      glyphs: style.glyphs ?? GLYPHS_URL,
      cached: this.map.quality.cachedMegabytes,
      ...(sprites.length ? { sprites } : {}),
    });
    if (!again) this.renderers.push(key);

    return { key, maxzoom, layers };
  }

  /**
   * A raster layer drawing the style's fills, lines and circles (or those `layers` keeps, then `extraLayers`, of the
   * same source); `size`: texture size of its tiles (512 by default: sharp lines)
   */
  raster(options: VectorRasterOptions = {}): RasterLayer {
    return this.rasterLayer(options);
  }

  /** `raster`'s layer */
  private rasterLayer(options: VectorRasterOptions): RasterLayer {
    const { layers = () => true, extraLayers = [], size: texture = 512, opacity = 1, before } = options;
    const drawn = (l: StyleLayer) => l.type !== 'symbol' && layers(l);
    // Every tile styled at the view's zoom, as MapLibre styles them: at the level of the tiles at the center (the
    // engine's: a tile of level z covers 256 CSS pixels at zoom z - 1, refined past √2 times that, so z - 1 is the
    // zoom rounded), which stay as they were, a tile coarser far away or standing in for the next level while it loads
    // looking as they do. Changed past 0.6 of a level (not back and forth round a half), the tiles drawn again, those
    // shown kept until replaced
    const level = (z: number) => Math.ceil(z - 0.5);
    const zoom = { styled: level(this.map.getCamera().zoom) };
    const loader = this.tileLoader(drawn, extraLayers, texture, () => zoom.styled);
    const layer = this.map.addRaster({
      url: '',
      size: texture,
      opacity,
      minZoom: options.minZoom ?? 0,
      maxZoom: options.maxZoom ?? 20,
      loader,
      ...(this.attribution ? { attribution: this.attribution } : {}),
      ...(before ? { before } : {}),
    });

    this.layers.push(layer);
    this.stopWith(
      layer,
      this.map.on('move', () => {
        const now = this.map.getCamera().zoom;

        if (Math.abs(now - zoom.styled) <= 0.6) return;
        zoom.styled = level(now);
        layer.redraw(`z${zoom.styled}`);
      }),
    );

    return layer;
  }

  /**
   * Trees on the style's woods, forests and grass (or the fill layers `layers` keeps) as 3D models, from street level
   * (`minZoom`, default 15): the basemap workers scatter them over the polygons of the vector tiles around the view, `spacing`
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
   * they have none (`'generated'`), or all flat. `raster` stays the lighter path for heavy styles and small devices.
   * Over the relief at the `'medium'` and `'low'` qualities, its fills and lines are drawn into raster tiles draped on
   * the ground (`raster`'s, 512 pixels, 256 at `'low'`; not picked), its buildings and circles as geometry: a weak
   * GPU's frames kept, for the draped tiles' pool of textures.
   * At night (`setSun`) the line layers `streets` keeps glow (by default those whose id names
   * a road, not its casing, a railway, a path or a tunnel).
   */
  vectors(options: VectorsOptions = {}): VectorLayer {
    return this.map.placeLayer(new VectorLayer(this.map, this, options), options.before);
  }

  /** @internal What it does for vector layer `layer` until the slices of draping, 3D Tiles and labels */
  vectorCompanions(layer: VectorLayerBase, options: VectorsOptions): VectorLayerCompanions {
    return new VectorLayerCompanions(this.context, layer, options);
  }

  /**
   * A symbol layer with the labels of the style's symbol layers (or those `layers` keeps): the labels of the style's
   * vector tiles the engine streams for the view (as MapLibre's symbol layers follow their source's tiles: coarser
   * tiles far away in a tilted view, with the few labels of their lower zoom; past the source's deepest level, cut from
   * its tiles there), the higher style layers placed first. It stays above the layers added after it unless one is
   * moved over it.
   */
  labels(options: LabelsOptions = {}): SymbolLayer {
    const { map, context } = this;
    const { layers = () => true } = options;
    const symbols = map.addSymbols({ data: [] });

    map.keepOnTop(symbols);
    context.layers.push(symbols);

    // Its icons from its sprites, in the map's icon atlas before the first tiles; with the buildings: a label in one
    // stands on its roof
    const ready = context.ready.then(async ({ style }) => {
      const icons = style.layers.some((l) => l.type === 'symbol' && l.layout?.['icon-image'] !== undefined);
      const sprites = icons ? await context.loadSprites(style.sprite) : [];

      if (icons) await context.addSprites();

      return {
        glyphs: style.glyphs ?? GLYPHS_URL,
        layers: style.layers.filter((l) => (l.type === 'symbol' && layers(l)) || l.type === 'fill-extrusion'),
        sprite: Object.assign({}, ...sprites.map((s) => s.icons)) as Record<string, unknown>,
      };
    });

    // Reported by the style's `ready`
    ready.catch(() => undefined);

    /** The engine's vector tile layer whose tiles bring the labels, drawing none of the style's layers */
    let tiles: VectorLayer | undefined;
    /** Whether the labels stand on the roofs, as last sent */
    let roofs: boolean | undefined;
    /** The labels' style sent to the engine, again when the basemap's buildings are raised or no longer (its tiles then
     * labelled again, on the roofs or on the ground) */
    const follow = async () => {
      const style = await ready;
      const others = context.layers.filter((l) => l !== symbols && l !== tiles);

      // Its vectors' style layers known first
      await Promise.all(others.map((l) => (l instanceof VectorLayerBase ? l.styled : undefined)));

      const raised = options.occluded ?? others.some(raisesBuildings);

      if (context.destroyed() || raised === roofs) return;
      roofs = raised;
      symbols.setStyle({ occluded: raised });
      // Its labels given before its style is sent: the first tiles cut with them
      if (!tiles) {
        tiles = this.vectors({ layers: () => false });
        tiles.worksFor = symbols;
      }
      tiles.setLabels(JSON.stringify({ ...style, roofs: raised }), symbols);
    };
    const refresh = () => {
      follow().catch(() => undefined);
    };
    const off = map.on('moveend', refresh);

    context.stopWith(symbols, () => {
      off();
      if (tiles && map.hasLayer(tiles)) tiles.remove();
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
    const run = () => {
      if (once.done) return;
      once.done = true;
      stop();
    };

    this.cleanup.push(run);
    layer.whenRemoved.push(run);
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
        this.map.icons.remove(this.iconPrefix, true);
      })
      .catch(() => undefined);
    if (this.ownPool) {
      this.pool.terminate();
    } else {
      // Shared workers: only its requests stop and its renderers go
      this.pool.cancel(this);
      this.renderers.forEach((key) => {
        this.pool.broadcast({ type: 'drop', key });
      });
    }
    this.renderers.length = 0;
  }
}
