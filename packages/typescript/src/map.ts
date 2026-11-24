/**
 * The map: canvas, camera, layers, events, overlays, credits and the frame loop. Frames are drawn on demand only: an
 * idle map costs nothing. Hover events are coalesced to one per frame, so the values computed for a mouse position are
 * drawn in the same frame. The engine's loading is in engine-loader.ts, its settings from the options in settings.ts,
 * the camera animations in animation.ts; the parts of the map with a state of their own (the drawing order of the
 * layers, the overlays and controls, the frame loop, the hover picking, the workers…) in map/.
 */

import { applyClipVolume, ClipVolumeHandles } from './analysis/clip-volume.ts';
import {
  drawSights,
  LineOfSight,
  type LineOfSightEnds,
  type LineOfSightOptions,
  type LineOfSightResult,
  measureSight,
  type SightHost,
} from './analysis/sight.ts';
import { applyViewshed, viewshedObservers } from './analysis/viewshed.ts';
import { BasemapLayers } from './cartography/basemap-layers.ts';
import { SEA } from './cartography/basemaps.ts';
import { addCrsGrid, type CrsGrid, type CrsGridOptions } from './cartography/crs-grid.ts';
import { type GeoPackageOptions, geoPackageLayers } from './cartography/geopackage.ts';
import { IGN_PRESETS } from './cartography/geoplateforme.ts';
import type { Glyphs } from './cartography/glyphs.ts';
import type { Icons, ImageOptions, Pixels } from './cartography/icons.ts';
import { addMgrsGrid, type MgrsGrid, type MgrsGridOptions } from './cartography/mgrs-grid.ts';
import { type NitfOptions, nitfLayers } from './cartography/nitflayer.ts';
import { type MbtilesOptions, mbtilesLayer, type PmtilesOptions, pmtilesLayer } from './cartography/pmtileslayer.ts';
import { RasterLayer } from './cartography/raster.ts';
import { rasterSource } from './cartography/raster-source.ts';
import { SymbolAtlases } from './cartography/symbol-atlases.ts';
import { SymbolLayer, type SymbolOptions, symbolStyle } from './cartography/symbols.ts';
import { VectorLayer } from './cartography/vectors.ts';
import { tileTriples } from './cartography/vectortiles/tiles.ts';
import { VectorTiles, type VectorTilesOptions } from './cartography/vectortiles.ts';
import { ExtrusionLayer, type ExtrusionOptions, extrusionStyle } from './city/extrusions.ts';
import { ModelLayer, type ModelOptions } from './city/models.ts';
import { Tiles3dLayer } from './city/tiles3d.ts';
import { addTrees, type TreeOptions } from './city/trees.ts';
import { VolumeLayer, type VolumeOptions, volumeStyle } from './city/volumes.ts';
import {
  CircleLayer,
  type CircleOptions,
  circleStyle,
  FillLayer,
  type FillOptions,
  fillStyle,
  LineLayer,
  type LineOptions,
  lineStyle,
} from './data/features.api.ts';
import type { Feature, Properties } from './data/features.ts';
import {
  type FeatureDataLayer,
  FOLLOW_REACH,
  type FollowedWfs,
  type FollowWfsOptions,
  followWfs,
} from './data/follow-wfs.ts';
import {
  destroyedEngine,
  type EngineClass,
  type EngineKind,
  engineUrl,
  gridUrl,
  loadEngine,
  rendererKind,
  tessUrl,
} from './engine-loader.ts';
import { type CrsLike, getCrs, gridNorth } from './geodesy/crs.ts';
import { panoramaHost } from './imagery/panorama-host.ts';
import { loadPanoramas, type PanoramaOptions, type Panoramas } from './imagery/panoramas.ts';
import { addPhoto, type PhotoOptions } from './imagery/photos.ts';
import { ProjectedImage, type ProjectedImageOptions, readPhoto } from './imagery/projected-image.ts';
import { Video, type VideoOptions } from './imagery/video.ts';
import { CustomLayer, type CustomLayerInterface } from './layers/custom.ts';
import { Layer } from './layers/layers.ts';
import { ShaderLayer, type ShaderLayerOptions } from './layers/shader.ts';
import { PointCloudLayer, type PointCloudOptions } from './lidar/pointclouds.ts';
import { type SplatsOptions, splatsTileset } from './lidar/splats.ts';
import { createCanvas, labelCanvas, watchContext, watchPixelRatio } from './map/canvas.ts';
import { checkBasemap, report, validateNetwork } from './map/checks.ts';
import { Clock } from './map/clock.ts';
import { Credits } from './map/credits.ts';
import type { MapDescription } from './map/description.ts';
import { DescriptionState } from './map/description-state.ts';
import { Effect, type EffectOptions } from './map/effect.ts';
import { collisionSettings, mapSettings, planeCode, sendRules } from './map/engine-settings.ts';
import { MapEngines } from './map/engines.ts';
import { MapListeners } from './map/events.ts';
import { FrameLoop } from './map/frame-loop.ts';
import { HoverPick, type HoverPicking, pickOnce } from './map/hover-pick.ts';
import type { InScene, SceneHost } from './map/in-scene.ts';
import { addSpec, type DescribedLayer, type LayerSpec, type Loaded, loadAll, loadSpec } from './map/layer-spec.ts';
import { LayerStack } from './map/layer-stack.ts';
import { OverlayHost } from './map/overlay-host.ts';
import { type QualitySettings, QualityWatch, qualitySettings, startLevel } from './map/quality.ts';
import { record } from './map/report.ts';
import { type BasemapWorkers, defaultWorkerUrl } from './map/workerpool.ts';
import { MapWorkers } from './map/workers.ts';
import { type MapXRSession, startXR, type XROptions, xrSupported } from './map/xr.ts';
import { NetworkLayer } from './networks/network.ts';
import { GroundLayer, type GroundOptions } from './relief/ground.ts';
import { atmosphereSettings, rgb, type Settings, terrainSettings } from './settings.ts';
import type {
  AnimationOptions,
  AtmosphereOptions,
  Basemap,
  CelestialBody,
  ClipVolume,
  ClockOptions,
  Collisions,
  FeatureHit,
  FirstPersonView,
  FitBoundsOptions,
  FitBox,
  FlyToOptions,
  FollowOptions,
  GeoMapOptions,
  Gestures,
  LoadingMode,
  LonLat,
  MapEvents,
  MapGpuTimings,
  MapMemory,
  MapReport,
  MapReportOptions,
  NetworkOptions,
  PickOptions,
  Point,
  Projection,
  Quality,
  RasterOptions,
  SunOptions,
  SwipeOptions,
  TerrainModel,
  TerrainOptions,
  Tiles3dOptions,
  ViewshedOptions,
} from './types.ts';
import { controlOf } from './ui/control-spec.ts';
import { AttributionControl, type Control, type ControlPosition } from './ui/controls.ts';
import { DEFAULT_GESTURES, Interaction, NO_GESTURES } from './ui/interaction.ts';
import type { Positioned } from './ui/overlay.ts';
import { easeTo, flyTo, type Step } from './util/animation.ts';
import { RAD } from './util/geo.ts';
import { clamp } from './util/math.ts';
import { onRequestRules } from './util/requests.ts';
import { sunPosition } from './util/sun.ts';
import type { Camera, Engine, PickHit, RasterLayerStats } from './wasm/isard_webgpu.js';
import { FlowLayer, type FlowOptions } from './weather/flow.ts';
import type { Grid } from './weather/grids.ts';

export type { LayerSpec } from './map/layer-spec.ts';

/** Where a map of the Earth opens without a camera given: Saint-Mandé, the IGN's home, its streets in view; of another
 * body, all of it */
const EARTH_START: Camera = { center: [2.4246, 48.8457], zoom: 13, pitch: 0, bearing: 0 };
const BODY_START: Camera = { center: [0, 0], zoom: 2, pitch: 0, bearing: 0 };

/** The eye's pitch at street level (degrees from straight down): off the vertical, where its heading means nothing */
const FIRST_PERSON_PITCH: [min: number, max: number] = [1, 179];

/** The eye's field of view at street level (degrees): from a telephoto to a wide angle, the projection still sane */
const FIRST_PERSON_FOV: [min: number, max: number] = [10, 140];

/** The least GPU memory budget a lost device leaves the map (bytes, `lighten`) */
const MIN_MEMORY = 64 * 2 ** 20;

/** A network's defaults: the values past which it is unreached (half an hour of travel, in seconds), its halo's
 * opacity at the middle of a line (a glow, not a second line) */
const NETWORK_MAX = 1800;
const NETWORK_HALO_OPACITY = 0.11;

/** A layer whose picked features come back with their properties (lines, circles, fills, extrusions, 3D Tiles…) */
const hasFeatures = (layer: Layer): layer is Layer & { featureAt(index: number): Feature | undefined } =>
  'featureAt' in layer && typeof layer.featureAt === 'function';

/** A map (see `GeoMap.create`); layers take it as their host */
/** The parts of a frame by their code in the engine's GPU timings (`Engine.gpuTimings`) */
const GPU_PARTS = ['backdrop', 'ground', 'layer', 'shadows', 'panorama', 'viewshed', 'projectors', 'effects'] as const;

export class GeoMap {
  readonly canvas: HTMLCanvasElement;
  #engine: Engine;
  /** The frames' parts timed on the GPU (`setGpuTiming`), again on a new engine */
  private gpuTiming = false;
  /** The work the map waits on before it is idle (`track`) */
  #working = 0;
  /** Its description as given, what `toSpec` gives and `setSpec` changes */
  readonly #description = new DescriptionState(this);
  /** The engine, made asynchronously, and the workers decoding its 3D Tiles */
  private readonly engines: MapEngines;
  /** The layers in drawing order and those kept on top */
  private readonly stack = new LayerStack(() => this.#engine);
  /** The basemap and the hillshade */
  private readonly basemaps: BasemapLayers;
  /** The glyphs and icons of the symbol layers */
  private readonly atlases: SymbolAtlases;
  /** The workers of the vector tiles, the relief and the reprojected rasters */
  private readonly workers: MapWorkers;
  private readonly container: HTMLElement;
  /** The canvas in the container, the markers and popups over it, the controls in its corners */
  private readonly overlays: OverlayHost;
  private readonly settings: Settings;
  /** @internal Where the basemap workers load the tessellation module from (`isard_tess_bg.wasm`) */
  readonly tessUrl: string;
  /** @internal Where the workers load the grid module from (`isard_grid_bg.wasm`) */
  readonly gridUrl: string;
  /** The GPU is lost (the WebGL context, the WebGPU device): nothing is drawn until a new engine is there */
  private lost = false;
  private gone = false;
  private readonly listeners = new MapListeners();
  /** @internal The map's clock (`setTime`, `play`): the time the layers that follow it show */
  readonly clock: Clock;
  /** Frames drawn on demand, with their events */
  private readonly frames: FrameLoop;
  private readonly resizeObserver: ResizeObserver;
  private readonly interaction: Interaction | undefined;
  /** The map is of the Earth: a basemap by default */
  private readonly earth: boolean;
  /** The body, as the option named it */
  private readonly body: CelestialBody | undefined;
  /** Credits of the raster layers that have some, and the attribution controls told when they change */
  private readonly credits = new Credits();
  /** The picking for 'hoverfeature', its answer emitted on a later frame */
  private readonly hoverPick = new HoverPick(
    () => this.engine,
    () => this.lost,
    (result) =>
      this.emit('hoverfeature', {
        point: [result.x, result.y],
        lonLat: result.lonLat,
        hit: result.hit && this.featureHit(result.hit, [result.x, result.y]),
      }),
  );
  /** What 'hoverfeature' looks for: within `radius` CSS pixels, in `layers` only if given */
  hoverPicking: HoverPicking = {};
  /** Vector tiles made by `vectorTiles()`, destroyed with the map */
  private readonly vectorSets = new Set<VectorTiles>();
  /** Stops watching the device pixel ratio */
  private readonly unwatchRatio: () => void;
  /** Stops following the page's request rules (`setRequestHeaders`, `setAllowedOrigins`) */
  private unwatchRules: () => void = () => undefined;
  /** The canvas's accessible name (`GeoMapOptions.ariaLabel`) */
  private ariaLabel = 'Map';
  /** Stops the camera following an instance (`follow`) */
  private unfollow: () => void = () => undefined;
  /** Stops listening to the canvas's context loss and restoration */
  private readonly unwatchContext: () => void;

  /** Loads the engine (once per page) and creates a map filling `container` */
  static async create(container: HTMLElement, given: GeoMapOptions = {}): Promise<GeoMap> {
    // A preset under the options given
    const options: GeoMapOptions = given.preset ? { ...IGN_PRESETS[given.preset], ...given } : given;
    // Before anything is created
    if (options.basemap !== undefined) checkBasemap(options.basemap);

    // The engine on wgpu (#146): WebGPU, else wgpu's WebGL2 fallback
    const kind = await rendererKind(options.renderer);
    const bindings = await loadEngine(kind, engineUrl(kind, options));
    const map = new GeoMap(container, options, bindings.Engine, kind);

    // Its device asked for: the map started on a placeholder meanwhile, its layers created on the engine once it is
    // there (as after a context loss)
    map.adopt(await map.engines.create(map.canvas, () => map.requestRender(), map.settings));
    // Its description's layers, in their order, what they read downloaded first
    const layers = options.layers ?? [];
    const loaded = await loadAll(map, layers);

    layers.forEach((spec, i) => {
      const done = loaded[i];

      if (done) map.#description.added(spec, done);
    });

    // A profiling script's page (`window.__isardProfile` set before isard loads): its maps, to time
    if (Reflect.get(globalThis, '__isardProfile')) {
      const maps: unknown = Reflect.get(globalThis, '__isardMaps');

      Reflect.set(globalThis, '__isardMaps', [...(Array.isArray(maps) ? maps : []), map]);
    }

    return map;
  }

  private constructor(container: HTMLElement, options: GeoMapOptions, engineClass: EngineClass, renderer: EngineKind) {
    this.engines = new MapEngines(engineClass, renderer, options);

    const workerUrl = options.basemapWorkerUrl ?? defaultWorkerUrl(options.assetsUrl);

    this.tessUrl = tessUrl(options);
    this.gridUrl = gridUrl(options);

    this.workers = new MapWorkers(
      workerUrl,
      options.workers,
      () => this.gone,
      this,
      () => this.quality.workers,
    );
    this.basemaps = new BasemapLayers(this, this.stack, workerUrl, options.basemapTileSize);
    this.container = container;
    this.canvas = createCanvas();
    // The engine takes the canvas for itself: it says how large a texture its device takes
    this.atlases = new SymbolAtlases(
      () => this.#engine.maxTextureSize(),
      options.glyphs,
      () => this.#engine,
    );
    this.overlays = new OverlayHost(container, this.canvas, this);
    this.earth = (options.body ?? 'earth') === 'earth';
    this.body = options.body;
    this.settings = mapSettings(options, this.earth, this.workers);
    this.frames = new FrameLoop(
      {
        engine: () => this.engine,
        camera: () => this.getCamera(),
        // Nothing drawn in its page without a context, nor during an immersive session (its own frames draw)
        lost: () => this.lost || this.#immersive,
        interacting: () => this.interaction?.active === true,
        customLayers: () => this.layers.some((layer) => layer instanceof CustomLayer),
        working: () => this.#working > 0,
        drawn: (hovered) => {
          this.qualityWatch?.frame(performance.now(), this.movingNow, this.frames.interval);
          // The picking pass sees the frame just drawn; its answer comes on a later frame
          if (hovered && this.listeners.has('hoverfeature')) this.hoverPick.request(hovered, this.hoverPicking);
          // Overlays follow the frame just drawn
          this.overlays.positionAll();
        },
      },
      this.listeners,
    );
    this.frames.setTargetFrameRate(options.targetFrameRate);
    // The engine is made asynchronously (`GeoMap.create` adopts it): a placeholder meanwhile
    this.#engine = destroyedEngine(EARTH_START);
    // Once it has an engine: a map whose creation failed before is not left following them
    this.unwatchRules = onRequestRules((rules) => sendRules(this.#engine, rules));
    // The browser may take the GPU away (driver reset, background tab on mobile): the map waits, then rebuilds. A
    // WebGPU device lost is watched with each engine (`adopt`)
    this.unwatchContext = watchContext(
      this.canvas,
      () => this.gpuLost(),
      () => this.restore(),
    );

    this.clock = new Clock(
      options.time,
      (now) => this.frames.flush(now),
      (now) => this.frames.due(now),
    );
    this.clock.watch(() => this.timeChanged());

    const start = this.earth ? EARTH_START : BODY_START;

    this.setCamera({ ...start, ...options });
    this.setBasemap(options.basemap ?? (this.earth ? 'osm-positron' : 'none'), options.hillshade ?? 0);
    if (options.sun) this.setSun(options.sun);
    this.resizeObserver = new ResizeObserver(() => this.resize());
    this.resizeObserver.observe(container);
    this.#quality = startLevel(options.quality);
    if (options.quality === 'auto') {
      this.qualityWatch = new QualityWatch('high', (level) => this.applyQuality(level));
      // The frames measured are those of a move
      this.on('movestart', () => {
        this.movingNow = true;
      });
      this.on('moveend', () => {
        this.movingNow = false;
      });
    }
    this.unwatchRatio = watchPixelRatio(() => this.resize());
    this.resize();

    this.interaction = (options.interactive ?? true) ? new Interaction(this, options.gestures) : undefined;
    this.ariaLabel = options.ariaLabel ?? 'Map';
    labelCanvas(this.canvas, this.getGestures().keyboard, this.ariaLabel);

    const attribution = options.attributionControl ?? true;
    const controls = options.controls ?? [];

    // The credits, unless the description's controls place them
    const credits =
      attribution !== false && !controls.some((spec) => spec.type === 'attribution')
        ? new AttributionControl(attribution === true ? {} : attribution)
        : undefined;

    if (credits) this.addControl(credits, 'bottom-right');

    const described = controls.map((spec) => {
      const { control, position } = controlOf(spec);

      this.addControl(control, position);

      return { spec, control };
    });

    this.#description.started(options, credits, described);
  }

  /** The element the map was created in */
  getContainer(): HTMLElement {
    return this.container;
  }

  getCanvas(): HTMLCanvasElement {
    return this.canvas;
  }

  /** @internal The engine (replaced after a context loss) */
  get engine(): Engine {
    return this.#engine;
  }

  /** Layers in drawing order (bottom first) */
  private get layers(): readonly Layer[] {
    return this.stack.layers;
  }

  /** Layers new layers go under */
  private get onTop(): Set<Layer> {
    return this.stack.onTop;
  }

  /** WebGPU devices lost so far: each one makes the next engine lighter (`lighten`) */
  #losses = 0;

  /** What the map draws through: `'webgpu'`, or `'webgl2'` (the fallback of a browser without WebGPU, or of a device
   * WebGPU kept losing) */
  /** An immersive session runs (`enterXR`): the map's own frames paused */
  #immersive = false;

  /**
   * Shows the map in an immersive session: in a headset (`'immersive-vr'`), or laid in the room (`'immersive-ar'`), as
   * `options` places it (a point of the map at the room's origin, its scale, its heading). Drawn through WebGPU where
   * the browser binds WebXR to it (`XRGPUBinding`), else through the WebGL2 fallback: the map created with
   * `renderer: 'webgl2'`. The map's own frames pause meanwhile; `end()` gives them back.
   * Rejects without WebXR or the session refused (it must start from a user's gesture: a click)
   */
  enterXR(mode: 'immersive-vr' | 'immersive-ar', options: XROptions = {}): Promise<MapXRSession> {
    return startXR(
      {
        engine: () => this.engine,
        renderer: () => this.renderer,
        canvas: () => this.canvas,
        center: () => this.getCamera().center,
        elevationAt: (lonLat) => this.elevationAt(lonLat),
        // Along a controller's ray, no screen point: a custom layer's object is not asked for
        featureAt: (hit) => this.featureHit(hit, [Number.NaN, Number.NaN]),
        pause: (paused) => {
          this.#immersive = paused;
          if (!paused) this.requestRender();
        },
      },
      mode,
      options,
    );
  }

  /** Whether this browser offers immersive sessions of `mode` (`enterXR`) */
  static xrSupported(mode: 'immersive-vr' | 'immersive-ar'): Promise<boolean> {
    return xrSupported(mode);
  }

  get renderer(): 'webgpu' | 'webgl2' {
    return this.engines.renderer;
  }

  /** The GPU is lost: nothing drawn, the engine dropped (`dropLostEngine`) */
  private gpuLost(): void {
    this.lost = true;
    this.frames.cancel();
    this.dropLostEngine();
  }

  /**
   * Follows the loss of `engine`'s WebGPU device (a phone taking its memory back, a driver reset, the GPU process
   * gone): while it is the map's, the map drops it and makes a new one at once, WebGPU having no event for the GPU
   * given back, lighter so as not to lose it again (`lighten`). The device of an engine the map freed itself
   * (replaced, the map destroyed) is lost too: not the map's any more, left be
   */
  private watchDevice(engine: Engine): void {
    void engine
      .gpuDevice()
      ?.lost.then(async (info) => {
        if (this.gone || this.#engine !== engine) return;
        this.gpuLost();

        const recovery = await this.lighten();

        console.warn(
          `isard: the GPU device was lost (${info.reason}: ${info.message}), the map made again (${recovery})`,
        );
        this.emit('gpulost', { reason: info.reason, message: info.message, losses: this.#losses, recovery });
        this.restore();
      })
      // The fallback's module not loaded: told, as a failed restore is
      .catch(report);
  }

  /**
   * After a device lost, the next engine lighter, the same scene then holding less: at the first loss the low quality
   * (one pixel a CSS pixel, no sun's shadows, one worker, fewer tiles far away) and half the GPU memory budget; at the
   * next one, the WebGL2 fallback (a phone whose WebGPU keeps losing its device: Safari's GPU process taking its
   * memory back) and half the budget again. What it did: `'lighter'` or `'webgl2'`
   */
  private async lighten(): Promise<'lighter' | 'webgl2'> {
    this.#losses += 1;
    this.settings.memory = Math.max(MIN_MEMORY, this.settings.memory / 2);
    this.settings.tilesCache /= 2;
    if (this.#losses === 1 || this.engines.renderer === 'webgl2') {
      this.qualityWatch = undefined;
      this.applyQuality('low');

      return 'lighter';
    }
    await this.engines.fallBack();

    return 'webgl2';
  }

  /**
   * The context is lost: its engine freed at once, the map's calls going to one that does nothing until `restore`
   * builds the next. The old engine's GPU objects went with the context: deleted now, it is silent (on the context
   * restored, each one warns); its 3D Tiles downloads stop. Its layers' updates meanwhile (a tile uploaded, labels)
   * would fail on the lost context, whose limits read 0
   */
  private dropLostEngine(): void {
    this.hoverPick.cancel();

    const camera = this.getCamera();

    // The videos and photos let go of it before it is freed: none calls it after (each attached again to the next)
    this.inScene.forEach((item) => {
      item.drop();
    });
    this.#engine.free();
    this.#engine = destroyedEngine(camera);
    // Glyph ranges and icons arriving meanwhile upload to it, not to the freed engine
    this.atlases.attach(this.#engine);
  }

  /** After the GPU lost: a new engine with the same camera, settings and layers (same handles, same order); the engine
   * made asynchronously, adopted once there */
  private restore(): void {
    if (this.gone) return;

    const make = () => this.engines.create(this.canvas, () => this.requestRender(), this.settings);

    make()
      .catch(async (error: unknown) => {
        // WebGPU giving no new device after a loss (an adapter refused): the WebGL2 fallback
        if (this.engines.renderer === 'webgl2') throw error;
        console.warn(`isard: no new WebGPU device (${String(error)}), the map made again through WebGL2`);
        await this.engines.fallBack();
        this.emit('gpulost', { reason: 'unknown', message: String(error), losses: this.#losses, recovery: 'webgl2' });

        return make();
      })
      .then((engine) => this.adopt(engine))
      .catch(report);
  }

  /** A new engine in place of the map's (a placeholder, or a lost one): the same camera, settings and layers (same
   * handles, same order) */
  private adopt(engine: Engine): void {
    if (this.gone) {
      engine.free();

      return;
    }
    this.hoverPick.cancel();

    const camera = this.getCamera();

    this.#engine.free();
    this.#engine = engine;
    this.lost = false;
    this.watchDevice(engine);
    // Still timed (profiling)
    if (this.gpuTiming) engine.setGpuTiming(true);
    this.setCamera(camera);
    this.atlases.attach(this.#engine);
    this.stack.reattach(this.#engine);
    this.applySwipe();
    // A street-level eye stays one in the new engine
    if (this.#firstPerson) this.setFirstPerson(this.#firstPerson);
    // What the old engine drew over the scene: the viewshed, the sun's shadows, the panoramas shown
    if (this.viewshed) this.setViewshed(this.viewshed);
    this.inScene.forEach((item) => {
      item.attach(this.engine);
    });
    if (this.sightLines.size > 0) drawSights(this.engine, [...this.sightLines]);
    applyClipVolume(this.engine, this.clipVolume, this.settings.body.radius);
    if (this.sun) this.setSun(this.sun);
    this.panoramaSets.forEach((set) => {
      if (set.current) void set.show(set.current.index).catch(report);
    });
    this.resize();
    this.requestRender();
  }

  /** The street-level eye, while there is one (`setFirstPerson`) */
  #firstPerson: Required<FirstPersonView> | undefined;

  /** The street-level eye, if the camera is one */
  get firstPerson(): Readonly<Required<FirstPersonView>> | undefined {
    return this.#firstPerson;
  }

  /**
   * Puts the camera at street level: an eye `height` metres above the ground, looking `bearing` and `pitch`, the
   * drag turning it around (the wheel narrows or widens its field of view); undefined gives back the camera turning
   * around a point, above where the eye stood, facing the same way
   */
  setFirstPerson(view: FirstPersonView | undefined): void {
    if (!view) {
      const was = this.#firstPerson;

      this.#firstPerson = undefined;
      if (was) this.setCamera({ center: was.lonLat, zoom: 18, pitch: 60, bearing: was.bearing });

      return;
    }

    const lonLat: LonLat = [view.lonLat[0], view.lonLat[1]];
    const eye = { height: 1.7, pitch: 90, fov: 75, ...view, lonLat };

    eye.pitch = clamp(eye.pitch, ...FIRST_PERSON_PITCH);
    eye.fov = clamp(eye.fov, ...FIRST_PERSON_FOV);
    eye.bearing = ((eye.bearing % 360) + 360) % 360;
    this.#firstPerson = eye;
    this.engine.setFirstPerson(eye.lonLat[0], eye.lonLat[1], eye.height, eye.bearing, eye.pitch, eye.fov);
    this.requestRender();
  }

  /** The swipe set (`setSwipe`), applied again with the layers' ids of a new engine */
  private swipe: SwipeOptions | undefined;

  /**
   * Compares two states of a place: `layers` shown on one side of a vertical line only, at `position` CSS pixels
   * from the left of the map (left of it by default, `side: 'right'` for the other), the layers beneath them on the
   * other side; `other`: layers shown on the other side only (two meshes of a place, each on its side). Set again as
   * the line moves (a slider, a drag); undefined stops
   */
  setSwipe(options: SwipeOptions | undefined): void {
    const used = options && (options.layers.length > 0 || (options.other?.length ?? 0) > 0);

    this.swipe = used ? { ...options, layers: [...options.layers], other: [...(options.other ?? [])] } : undefined;
    this.applySwipe();
    this.requestRender();
  }

  private applySwipe(): void {
    const s = this.swipe;
    const idsOf = (layers: readonly Layer[] | undefined) =>
      Uint32Array.from(
        (layers ?? []).filter((l) => l.id >= 0),
        (l) => l.id,
      );
    const ids = idsOf(s?.layers);
    const others = idsOf(s?.other);
    const shown = ids.length > 0 || others.length > 0;

    this.engine.setSwipe(s && shown ? s.position : Number.NaN, s?.side === 'right', ids, others);
  }

  /** @internal Forgets a removed layer */
  detach(layer: Layer): void {
    this.stack.forget(layer);
    this.credits.forget(layer);
  }

  /** @internal The layer is on the map */
  hasLayer(layer: Layer): boolean {
    return !this.gone && this.stack.has(layer);
  }

  private addLayer<L extends Layer>(layer: L): L {
    try {
      layer.attach(this.engine);
    } catch (error) {
      // A context lost before the browser says so (its event comes later): nothing could be made on it, the layer is
      // made with the others on the next engine (`restore`). Any other failure is the caller's
      if (!this.contextLost()) throw error;
    }
    // Under the layers kept on top (the basemap's labels)
    this.stack.add(layer);
    this.requestRender();

    return layer;
  }

  /** Whether the canvas's WebGL context is lost, its event come or not */
  private contextLost(): boolean {
    // On a WebGPU canvas, no WebGL context: null, nothing taken
    return this.lost || this.canvas.getContext('webgl2')?.isContextLost() === true;
  }

  /** @internal Keeps a layer above the layers added after it (they go under it), as the labels of a basemap */
  keepOnTop(layer: Layer): void {
    this.onTop.add(layer);
  }

  /** @internal Moves a layer under `before`, or on top of all */
  moveLayer(layer: Layer, before: Layer | undefined): void {
    this.stack.move(layer, before);
    this.requestRender();
  }

  /** @internal See `LayerHost.replaceLayer` */
  replaceLayer(layer: Layer, old: number): void {
    this.stack.replace(layer, old);
  }

  // ── Events ──

  /** Listens to an event; returns the function that stops listening */
  on<K extends keyof MapEvents>(type: K, listener: (event: MapEvents[K]) => void): () => void {
    return this.listeners.on(type, listener);
  }

  /** @internal Calls the listeners; one that throws is reported and does not stop the others nor the frame */
  emit<K extends keyof MapEvents>(type: K, event: MapEvents[K]): void {
    this.listeners.emit(type, event);
  }

  // ── Camera ──

  #quality: Quality = 'high';
  /** 'auto': the frames watched, the map stepped down while they stay slow */
  private qualityWatch: QualityWatch | undefined;
  private movingNow = false;

  /** The map's quality: `'high'`, `'medium'` or `'low'` (as `GeoMapOptions.quality` says; `'auto'` the level it
   * stepped down to) */
  getQuality(): Quality {
    return this.#quality;
  }

  /** @internal What its quality draws */
  get quality(): QualitySettings {
    return qualitySettings(this.#quality);
  }

  /** Sets the map's quality (`GeoMapOptions.quality`); `'auto'` starts again from `'high'` */
  setQuality(quality: Quality | 'auto'): void {
    this.qualityWatch = quality === 'auto' ? new QualityWatch('high', (level) => this.applyQuality(level)) : undefined;
    this.applyQuality(quality === 'auto' ? 'high' : quality);
  }

  /** The frames a second the map draws at most (`GeoMapOptions.targetFrameRate`); undefined: the display's rate */
  setTargetFrameRate(rate: number | undefined): void {
    this.frames.setTargetFrameRate(rate);
    this.requestRender();
  }

  private applyQuality(quality: Quality): void {
    if (quality === this.#quality) return;
    this.#quality = quality;
    // The canvas at its pixel ratio, the sun's shadows, the layers' detail
    this.resize();
    if (this.sun) this.setSun(this.sun);
    this.layers.forEach((layer) => {
      layer.qualityChanged();
    });
    this.emit('quality', { quality });
    this.requestRender();
  }

  getCamera(): Camera {
    return this.frames.camera ?? this.engine.camera();
  }

  setCamera(camera: Partial<Camera>): void {
    const c = { ...this.getCamera(), ...camera };

    this.engine.setCamera(c.center[0], c.center[1], c.zoom, c.pitch, c.bearing);
    this.requestRender();
  }

  /**
   * The camera following instance `index` of a model layer as it moves along its path (`ModelInstance.path`): in the
   * center at each change of the map's time (`'time'`), turned with it from behind (`turn`), at `zoom` and `pitch` if
   * given; another call follows another, none stops. The instance gone (its layer removed), the camera stays
   */
  follow(layer?: ModelLayer, index = 0, options: FollowOptions = {}): void {
    this.unfollow();
    this.unfollow = () => undefined;
    if (!layer) return;

    const { zoom, pitch, turn = true } = options;
    const place = (first: boolean) => {
      const at = layer.position(index);

      if (!at) return;
      this.setCamera({
        center: at.lonLat,
        ...(turn ? { bearing: at.heading } : {}),
        ...(first && zoom !== undefined ? { zoom } : {}),
        ...(first && pitch !== undefined ? { pitch } : {}),
      });
    };

    place(true);
    this.unfollow = this.on('time', () => place(false));
  }

  /** Animated move to a camera: over `duration` milliseconds (or the options), ease-out by default */
  easeTo(camera: Partial<Camera>, options: number | AnimationOptions = 600): void {
    const from = this.getCamera();
    const to = { ...from, ...camera };

    this.animate(easeTo(() => this.engine, from, to, options));
    // The destination's tiles load during the flight (as Cesium does)
    this.engine.preload(to.center[0], to.center[1], to.zoom, to.pitch, to.bearing);
  }

  /**
   * Flight to a camera that zooms out on its way and back in (van Wijk and Nuij's optimal path, as MapLibre's
   * `flyTo`): long moves stay readable. Pitch and bearing follow the progress.
   */
  flyTo(camera: Partial<Camera>, options: FlyToOptions = {}): void {
    const from = this.getCamera();
    const to = { ...from, ...camera };
    const viewport = Math.max(this.canvas.clientWidth, this.canvas.clientHeight);

    this.animate(flyTo(() => this.engine, from, to, viewport, options));
    this.engine.preload(to.center[0], to.center[1], to.zoom, to.pitch, to.bearing);
  }

  /**
   * Moves the camera to frame a box: a ground box (`[west, south, east, north]`), or a box in space (a building, a
   * pipe underground: `{ bounds, bottom, top }`, altitudes in metres), all its corners within the canvas less the
   * padding, at the pitch and bearing given (default the current ones); an ease, a flight with `fly`, a jump with
   * `duration: 0`
   */
  fitBounds(box: FitBox | FitBox['bounds'], options: FitBoundsOptions = {}): void {
    const { bounds, bottom = 0, top = bottom } = Array.isArray(box) ? { bounds: box } : box;
    const current = this.getCamera();
    const room = options.padding ?? 40;
    const padding =
      typeof room === 'number'
        ? [room, room, room, room]
        : [room.top ?? 0, room.right ?? 0, room.bottom ?? 0, room.left ?? 0];
    const camera = this.engine.fitCamera(
      Float64Array.from(bounds),
      bottom,
      top,
      Float64Array.from(padding),
      options.pitch ?? current.pitch,
      options.bearing ?? current.bearing,
    );

    if (!camera) throw new Error('isard: fitBounds needs a box, west not past east nor south past north');

    const to = { ...camera, zoom: Math.min(camera.zoom, options.maxZoom ?? Number.POSITIVE_INFINITY) };

    if (options.duration === 0) this.setCamera(to);
    else if (options.fly) this.flyTo(to, options);
    else this.easeTo(to, { duration: 600, ...options });
  }

  /** Height of the French geoid above the ellipsoid at a position (metres; 0 away from France): what turns an
   * altitude (NGF-IGN69: the BD TOPO's, the RGE ALTI's) into a height above the ellipsoid (`fitBounds`, `refine`) */
  geoidHeight([lon, lat]: LonLat): number {
    return this.engines.geoidHeight(lon, lat);
  }

  /** Longitudes and latitudes the view covers on the ground: `[west, south, east, north]` */
  getBounds(): [west: number, south: number, east: number, north: number] {
    const [west = -180, south = -85, east = 180, north = 85] = this.engine.bounds();

    return [west, south, east, north];
  }

  // <api:settings> made by `bun run api` from the Rust declarations: not to edit
  /** Lowest zoom the camera goes down to (default 0) */
  setMinZoom(minZoom: number): void {
    this.settings.zoomRange[0] = minZoom;
    this.engine.setZoomRange(...this.settings.zoomRange);
    this.requestRender();
  }

  /** Lowest zoom the camera goes down to (default 0) */
  getMinZoom(): number {
    return this.settings.zoomRange[0];
  }

  /** Highest zoom the camera goes up to (default 22) */
  setMaxZoom(maxZoom: number): void {
    this.settings.zoomRange[1] = maxZoom;
    this.engine.setZoomRange(...this.settings.zoomRange);
    this.requestRender();
  }

  /** Highest zoom the camera goes up to (default 22) */
  getMaxZoom(): number {
    return this.settings.zoomRange[1];
  }

  /** Highest pitch, degrees, up to 85 (default 70) */
  setMaxPitch(maxPitch: number): void {
    this.settings.maxPitch = maxPitch;
    this.engine.setMaxPitch(this.settings.maxPitch);
    this.requestRender();
  }

  /** Highest pitch, degrees, up to 85 (default 70) */
  getMaxPitch(): number {
    return this.settings.maxPitch;
  }

  /** Color behind the map (sky of tilted flat views), a CSS color (default `#f2f2f0`; black off the Earth) */
  setBackground(background: string): void {
    this.settings.background = rgb(background);
    this.engine.setBackground(...this.settings.background);
    this.requestRender();
  }

  // </api:settings>

  /** Sky over the plane and the fog of the ground (see `GeoMapOptions.atmosphere`); undefined to remove them */
  setAtmosphere(options: AtmosphereOptions | undefined): void {
    this.settings.atmosphere = atmosphereSettings(options);
    this.engine.setAtmosphere(this.settings.atmosphere);
    this.requestRender();
  }

  setProjection(projection: Projection): void {
    this.settings.globe = projection === 'globe';
    this.settings.plane = planeCode(projection);
    this.engine.setGlobe(this.settings.globe);
    this.engine.setPlane(this.settings.plane);
    this.requestRender();
  }

  /** What the camera does not go through (see `GeoMapOptions.collisions`), the defaults for what is left out: `{}`
   * for the relief alone, 2 m under the eye */
  setCollisions(collisions: Collisions): void {
    const { ground, buildings, clearance } = collisionSettings(collisions);

    this.settings.collisions = { ground, buildings, clearance };
    this.engine.setCollisions(ground, buildings, clearance);
    this.requestRender();
  }

  /** Seen through parallel rays, or in perspective (see `GeoMapOptions.orthographic`) */
  setOrthographic(orthographic: boolean): void {
    this.settings.orthographic = orthographic;
    this.engine.setOrthographic(orthographic);
    this.requestRender();
  }

  /** How tiles load and show (see `LoadingMode`) */
  setLoading(mode: LoadingMode): void {
    this.settings.loading = mode;
    this.engine.setImmediateLoading(mode === 'immediate');
    this.requestRender();
  }

  /** Space behind the globe (stars, atmosphere halo) */
  setSky(enabled: boolean): void {
    this.settings.sky = enabled;
    this.engine.setSky(enabled);
    this.requestRender();
  }

  // ── Time ──

  /** The map's time: what the layers that follow it show (rasters by `{time}`, features and 3D Tiles by their dates,
   * winds and the sun with `clock`), held within the clock's range when it has one; a `'time'` event */
  setTime(time: Date | number): void {
    this.clock.set(time);
  }

  /** The map's time */
  getTime(): Date {
    return new Date(this.clock.time);
  }

  /** Runs the map's clock: from its time, at `speed` over `range` (from its start when the time is past it), looping
   * unless `loop: false`; a `'time'` event a frame */
  play(options: ClockOptions = {}): void {
    this.clock.play(options);
  }

  /** Stops the map's clock where it is */
  pause(): void {
    this.clock.pause();
  }

  /** The map's clock runs (`play`) */
  isPlaying(): boolean {
    return this.clock.playing;
  }

  /** How the map's clock runs (`play`, `setClock`): its speed, its range, its looping, the steps it runs through */
  getClock(): { speed: number; range: [Date, Date] | undefined; loop: boolean; steps: Date[]; hold: number } {
    return this.clock.options;
  }

  /** Sets how the map's clock runs without starting or stopping it */
  setClock(options: ClockOptions): void {
    this.clock.configure(options);
    this.clock.set(this.clock.time);
  }

  /** The time changed, or the clock started or stopped: the sun following it, the listeners told */
  private timeChanged(): void {
    if (this.sun?.clock) this.setSun(this.sun);
    this.emit('time', { time: this.getTime(), playing: this.clock.playing });
  }

  /** The viewshed set, set again in a new engine */
  private viewshed: ViewshedOptions | readonly ViewshedOptions[] | undefined;
  /** The videos and the photos in the scene, given again to a new engine */
  private readonly inScene = new Set<InScene>();
  /** The lines of sight drawn, given again to a new engine */
  private readonly sightLines = new Set<LineOfSight>();
  /** What the videos and the photos need of the map */
  private readonly sceneHost: SceneHost = {
    requestRender: () => this.requestRender(),
    elevationAt: (lonLat) => this.elevationAt(lonLat),
    forget: (item) => this.inScene.delete(item),
  };

  /** The sun set, set again in a new engine */
  private sun: SunOptions | undefined;

  /**
   * The sun casting shadows: the buildings, trees, models, 3D Tiles and the relief shade the ground and one another,
   * the walls turned away from it are in their own shade; the labels stay over them. The sun stands where it is at
   * `date` over the map's center (now by default), or at `azimuth` and `altitude`. As it sets the night falls (`night`
   * to set it by hand): the scene tinted in its blue, the windows of the buildings and the streets of `vectors()` lit,
   * the labels light on dark.
   * The shadows cover the ground around the view's center, fading out away from it, and cost two more depth passes
   * of the solid scene each frame. Undefined removes them
   */
  setSun(options: SunOptions | undefined): void {
    this.sun = options;
    if (!options) {
      this.engine.setSun(Number.NaN, Number.NaN, 0, 0);
      this.requestRender();

      return;
    }

    const { azimuth, altitude } =
      options.azimuth !== undefined && options.altitude !== undefined
        ? { azimuth: options.azimuth, altitude: options.altitude }
        : sunPosition(options.clock ? this.getTime() : (options.date ?? new Date()), this.getCamera().center);
    // The twilight: from 6° above the horizon to 6° under it, smoothly
    const dusk = Math.min(1, Math.max(0, (6 - altitude) / 12));
    const night = Math.min(1, Math.max(0, options.night ?? dusk * dusk * (3 - 2 * dusk)));
    // The shadows fade with the sun's light; none at a low quality (its light and the night stay)
    const opacity = this.quality.shadows ? Math.min(1, Math.max(0, options.opacity ?? 0.35)) * (1 - night) : 0;

    this.engine.setSun(azimuth, altitude, opacity, night);
    this.requestRender();
  }

  /** Tints what can be seen from a point and what is hidden from it, within a range, all around or within a cone
   * (`direction`): the relief, extrusions, 3D Tiles and models hide what lies behind them. The relief within the
   * observers' ranges is loaded for them, finer near them, wherever the view is (an observer off screen); the
   * extrusions, 3D Tiles and models only as the map loaded them for its view. On a map without any of them (no
   * `terrain`, no buildings) nothing hides anything: the whole range is seen. Several observers (16 at most): what
   * any of them sees is seen, what is hidden from all those that reach it is hidden, in the colors and opacity of
   * the first. Undefined or none removes it; an observer without a `position` as `[longitude, latitude]` throws, the
   * viewshed left as it was */
  setViewshed(options: ViewshedOptions | readonly ViewshedOptions[] | undefined): void {
    const observers = viewshedObservers(options);

    this.viewshed = options;
    if (applyViewshed(this.engine, observers)) this.requestRender();
  }

  /**
   * An effect over the frame, in WGSL (`EffectOptions`): drawn over the whole frame once it is drawn, labels and
   * overlays' images included, the effects one after the other in their `order`. An outline from the scene's depth,
   * a color grading, a fog. Through WebGPU and the WebGL2 fallback; one that does not compile is reported in the
   * console and left out. An effect that moves with the time (`fx.size.z`) asks for its frames
   * (`requestRender`)
   */
  addEffect(options: EffectOptions): Effect {
    const effect = new Effect(this.sceneHost, options);

    effect.attach(this.engine);
    this.inScene.add(effect);
    this.requestRender();

    return effect;
  }

  /** A video in the scene. From a `camera`, thrown onto the scene as it saw it (a street camera's stream on the
   * buildings it sees, a drone's video on the relief): on the relief, the 3D Tiles, the extrusions and the models within
   * its angles of view and its range, hidden where it does not see: the relief within its range is loaded for it,
   * wherever the view is (a camera off screen); the extrusions, 3D Tiles and models hide only as the map loaded them for
   * its view.
   * On `corners`, laid on a quad in space (a screen, a façade), hidden behind what stands before it. Its frames are
   * copied as they come; `remove()` takes it off */
  addVideo(options: VideoOptions): Video {
    const video = new Video(this.sceneHost, options);

    this.inScene.add(video);
    video.attach(this.engine);
    this.requestRender();

    return video;
  }

  /** Whether a point sees another: the solid scene's depth drawn from the one looking at the other (the relief, the 3D
   * Tiles, the extrusions, the models; what the map has loaded for its view only: `addLineOfSight` loads the relief
   * along its line), the first surface in the way placed along the line, the relief's profile under it. Resolves once
   * the map has loaded what it was loading, and a frame or two later; nothing drawn (`addLineOfSight` draws one) */
  lineOfSight(ends: LineOfSightEnds, { timeout = 5000 } = {}): Promise<LineOfSightResult> {
    return measureSight(this.sightHost, ends, timeout);
  }

  /** A line of sight drawn in the scene: in one color up to the first surface in the way, in another past it, faint
   * behind what hides it; the relief along it loaded for it, wherever the view is, and measured again as the tiles
   * arrive (`measure()` gives what it measured once the map has loaded them) */
  addLineOfSight(options: LineOfSightOptions): LineOfSight {
    const line = new LineOfSight(this.sightHost, options);

    this.sightLines.add(line);
    drawSights(this.engine, [...this.sightLines]);

    return line;
  }

  /** What a line of sight needs of the map */
  private readonly sightHost: SightHost = {
    engine: () => this.engine,
    elevationAt: (lonLat) => this.elevationAt(lonLat),
    requestRender: () => this.requestRender(),
    whenIdle: () => this.whenIdle(),
    drawSights: () => drawSights(this.engine, [...this.sightLines]),
    forget: (line) => this.sightLines.delete(line),
  };

  /** Throws a photo onto the scene from the camera that took it, as it saw it (an oblique aerial photo, a terrestrial
   * one, a historical survey over today's model): on the relief, the 3D Tiles, the extrusions and the models within its
   * angles of view and its range, hidden where it does not see, as a video from a camera (`addVideo`). Several are
   * laid in the order added, the last over the others. Resolves once the photo is read (shrunk to 8192 pixels a side
   * at most); `remove()` takes it off */
  async addProjectedImage(options: ProjectedImageOptions): Promise<ProjectedImage> {
    const bitmap = await readPhoto(options.image);
    const photo = new ProjectedImage(this.sceneHost, bitmap, options);

    if (this.gone) {
      bitmap.close();
      throw new Error('isard: the map was destroyed before the photo was read');
    }
    this.inScene.add(photo);
    photo.attach(this.engine);
    this.requestRender();

    return photo;
  }

  private clipVolume: ClipVolume | undefined;
  /** The clipping volume's handles over the map, while it has them */
  private clipHandles: ClipVolumeHandles | undefined;

  /** Cuts the 3D layers (models, 3D Tiles, extrusions, point clouds) by a volume, a box, a cylinder or a prism on a
   * polygon: what lies inside it, or outside it (`cut`), the faces the cut opens filled; with `handles`, sized and
   * moved with the pointer (`'clipvolume'` tells each change). Undefined removes it */
  setClipVolume(volume: ClipVolume | undefined): void {
    this.clipVolume = volume;
    applyClipVolume(this.engine, volume, this.settings.body.radius);
    if (volume?.handles) {
      this.clipHandles ??= this.addClipHandles(volume);
      this.clipHandles.set(volume);
      this.overlays.position(this.clipHandles);
    } else if (this.clipHandles) {
      this.overlays.detach(this.clipHandles, this.clipHandles.element);
      this.clipHandles = undefined;
    }
    this.requestRender();
  }

  /** The clipping volume set (`setClipVolume`), as its handles left it */
  getClipVolume(): ClipVolume | undefined {
    return this.clipVolume;
  }

  private addClipHandles(volume: ClipVolume): ClipVolumeHandles {
    const handles = new ClipVolumeHandles(
      {
        project: (lonLat, height) => this.project(lonLat, height),
        unproject: (point) => this.unproject(point),
        elevationAt: (lonLat) => this.elevationAt(lonLat),
        getCanvas: () => this.canvas,
        moved: (moved) => {
          this.setClipVolume(moved);
          this.emit('clipvolume', moved);
        },
      },
      volume,
      this.settings.body.radius,
    );

    this.overlays.attach(handles, handles.element);

    return handles;
  }

  /** Relief under the basemap: true for the body's terrain model (on the Earth the worldwide Terrain Tiles, NASA's
   * on the Moon and Mars), one of the Earth's models by name (`'ign'`), its options, or false; on another body, its
   * options with a `url` */
  setTerrain(terrain: boolean | TerrainModel | TerrainOptions): void {
    this.settings.terrain = terrainSettings(terrain, this.body, this.settings.body, this.workers);

    const t = this.settings.terrain;

    this.engine.setTerrain(t?.url, t?.exaggeration ?? 1, t?.maxZoom, t?.geoid, t?.loader);
    this.layers.forEach((layer) => {
      layer.reliefChanged();
    });
    this.credits.changed();
    this.requestRender();
  }

  /** @internal Whether a relief is under the basemap: the fills of vector tiles drawn as geometry need their prisms */
  get hasRelief(): boolean {
    return this.settings.terrain !== undefined;
  }

  /** @internal The credits of the raster layers (the basemap first) and of the relief in use, each once */
  attributions(): string[] {
    return this.credits.of(this.layers, this.settings.terrain?.attributions ?? []);
  }

  /** @internal Calls `listener` when the credits change; returns what stops it */
  onAttributionChange(listener: () => void): () => void {
    return this.credits.onChange(listener);
  }

  /** The GPU memory its layers hold (bytes): the tiles of the 3D Tiles and point clouds, kept within the budget
   * (`GeoMapOptions.memory`), the rasters' pools */
  memory(): MapMemory {
    // Two numbers a layer, its id and its bytes, the relief's (id 0) last
    const pairs = this.engine.memory();
    const byId = new Map(Array.from({ length: pairs.length / 2 }, (_, i) => [pairs[2 * i], pairs[2 * i + 1] ?? 0]));
    const layers = this.layers.flatMap((layer) => {
      const bytes = layer.id >= 0 ? byId.get(layer.id) : undefined;

      return bytes === undefined ? [] : [{ layer, bytes }];
    });

    return {
      budget: this.settings.memory,
      held: [...byId.values()].reduce((sum, bytes) => sum + bytes, 0),
      layers,
    };
  }

  /**
   * Where the map spends its time: records it for `seconds` (default 5; move it meanwhile, a map standing still draws
   * nothing), then reads its layers. Its frames, their GPU time by layer, the main thread's long tasks, the requests
   * of the page and its workers by server, the layers' counters and memory, and the causes found, each with what to
   * do about it. Costs nothing outside a report; the GPU times the last third, slower.
   */
  report(options: MapReportOptions = {}): Promise<MapReport> {
    return record(
      {
        renderer: this.renderer,
        layers: this.layers,
        watch: (watcher) => this.frames.watch(watcher),
        gpuTiming: () => this.gpuTiming,
        setGpuTiming: (on) => this.setGpuTiming(on),
        gpuTimings: () => this.gpuTimings(),
        rasterStats: () => this.stats(),
        memory: () => this.memory(),
      },
      options.seconds,
    );
  }

  /** Tile counters of the raster layers, for diagnostics */
  stats(): RasterLayerStats[] {
    return this.engine.stats();
  }

  /** Times the parts of each frame on the GPU (`gpuTimings`): timestamps, read a few frames later, each part drawn in
   * a pass of its own meanwhile (slower); false where the device cannot (`timestamp-query`: not the WebGL2 fallback) */
  setGpuTiming(on: boolean): boolean {
    this.gpuTiming = this.engine.setGpuTiming(on);

    return this.gpuTiming;
  }

  /** The GPU time of the last frame measured (`setGpuTiming`), in all and by part: the backdrop, the ground (the raster
   * layers over the relief), each layer, the shadows, the panorama, the viewshed (ms) */
  gpuTimings(): MapGpuTimings | undefined {
    // The frame's number, then each part's code, layer id (-1 for none) and milliseconds
    const flat = this.engine.gpuTimings();

    if (flat.length === 0) return undefined;

    // A part timed in several passes (a layer's passes off the frame, the scene's depths and its shadows): their sum,
    // where it came first
    const summed = Array.from({ length: (flat.length - 1) / 3 }, (_, k) => flat.subarray(1 + k * 3, 4 + k * 3)).reduce(
      (sums, [code = 0, id = -1, ms = 0]) => {
        const key = `${code}|${id}`;
        const sum = sums.get(key);

        if (sum) sum.ms += ms;
        else sums.set(key, { code, id, ms });

        return sums;
      },
      new Map<string, { code: number; id: number; ms: number }>(),
    );
    const parts = [...summed.values()].map(({ code, id, ms }) => {
      const layer = id >= 0 ? this.layers.find((l) => l.id === id) : undefined;

      return { part: GPU_PARTS[code] ?? 'layer', ms, ...(layer && { layer }) };
    });

    return { frame: flat[0] ?? 0, ms: parts.reduce((sum, p) => sum + p.ms, 0), parts };
  }

  /**
   * The feature under a screen point (CSS pixels), undefined if none: its layer id and index. Reads the pixels around
   * the point of an offscreen picking pass, whatever the number of features, once the GPU is done (a frame or two
   * later: the GPU is not waited for). On hover, listen to 'hoverfeature' instead.
   */
  async pick(point: Point, { radius = 0, layers }: PickOptions = {}): Promise<PickHit | undefined> {
    const only = layers && Uint32Array.from(layers.map((l) => l.id));

    return (await pickOnce(() => this.engine, point, radius, only))?.hit;
  }

  /**
   * The feature under a screen point (CSS pixels), or the nearest one within `radius` pixels: its layer handle, its
   * index there and, for line, circle and fill layers, the feature itself; undefined if none. `layers` restricts the
   * search to some layers (the others hide nothing).
   */
  async pickFeature(point: Point, options: PickOptions = {}): Promise<FeatureHit | undefined> {
    const hit = await this.pick(point, options);

    return hit && this.featureHit(hit, point);
  }

  /** A hit at `point` with its layer handle and feature (a custom layer's: what its `pick` answers there); undefined
   * if the layer is gone */
  private featureHit(hit: PickHit, point: Point): FeatureHit | undefined {
    const layer = this.layers.find((l) => l.id === hit.layer);

    if (!layer) return undefined;
    if (layer instanceof CustomLayer) {
      const object = layer.pickAt(point);

      return { layer, index: hit.index, feature: undefined, ...(object !== undefined && { object }) };
    }

    const feature = hasFeatures(layer) ? layer.featureAt(hit.index) : undefined;

    return { layer, index: hit.index, feature };
  }

  /** Screen point (CSS pixels) of a position on the ground (the relief), or `height` metres above it, undefined
   * behind the camera */
  project(lonLat: LonLat, height = 0): Point | undefined {
    return this.engine.project(lonLat[0], lonLat[1], height);
  }

  /** Position under a screen point (CSS pixels), undefined above the horizon */
  unproject(point: Point): LonLat | undefined {
    return this.engine.ground(point[0], point[1]);
  }

  /** Coordinates in `crs` (metres of a projected CRS: easting, northing) under a screen point (CSS pixels), by default
   * in the map's own projection (`projection: 'EPSG:2154'`, `'EPSG:5490'`), else Web Mercator's (EPSG:3857); undefined
   * above the horizon */
  projected(point: Point, crs?: CrsLike): [x: number, y: number] | undefined {
    const lonLat = this.unproject(point);
    const code = this.settings.plane;

    if (!lonLat) return undefined;

    const [x = Number.NaN, y = Number.NaN] = getCrs(crs ?? (code ? `EPSG:${code}` : 'EPSG:3857')).forward(lonLat);

    return [x, y];
  }

  /**
   * Street-level panoramas (oriented images of a vehicle's cameras, the iTowns immersive format): their positions
   * and calibrations loaded, none shown until `show`, which projects one onto the scene around it
   */
  async addPanoramas(options: PanoramaOptions): Promise<Panoramas> {
    const host = panoramaHost(this, (lon, lat) => this.engines.geoidHeight(lon, lat));
    const panoramas = await loadPanoramas(host, options);

    this.panoramaSets.add(panoramas);
    panoramas.whenRemoved.push(() => {
      this.panoramaSets.delete(panoramas);
    });

    return panoramas;
  }

  /** The panorama sets, their panorama shown again in a new engine */
  private readonly panoramaSets = new Set<Panoramas>();

  /** Altitude of the relief at a position, in metres (exaggeration included): from the copy of its tiles the map
   * keeps, as fine as the tiles loaded there; undefined without relief or where none is loaded yet */
  elevationAt(lonLat: LonLat): number | undefined {
    return this.engine.elevationAt(lonLat[0], lonLat[1]);
  }

  /** Metres on the ground per CSS pixel at a screen point (default the center of the map), across the screen: for a
   * scale bar; undefined above the horizon */
  metersPerPixel(point?: Point): number | undefined {
    const [x, y] = point ?? [this.canvas.clientWidth / 2, this.canvas.clientHeight / 2];
    const a = this.unproject([x - 0.5, y]);
    const b = this.unproject([x + 0.5, y]);

    if (!a || !b) return undefined;

    // Haversine, on the mean radius of the body
    const [dLat, dLon] = [(b[1] - a[1]) * RAD, (b[0] - a[0]) * RAD];
    const h = Math.sin(dLat / 2) ** 2 + Math.cos(a[1] * RAD) * Math.cos(b[1] * RAD) * Math.sin(dLon / 2) ** 2;

    return 2 * this.settings.body.radius * Math.asin(Math.min(1, Math.sqrt(h)));
  }

  /** The camera's gestures now (`Gestures`): each one on or off, their speeds */
  getGestures(): Required<Gestures> {
    return this.interaction?.gestures ?? { ...DEFAULT_GESTURES, ...NO_GESTURES };
  }

  /** Turns gestures on or off, changes their speeds (`Gestures`): the ones given, the others kept
   * (`setGestures({ doubleClickZoom: false })` while a drawing takes double clicks) */
  setGestures(gestures: Gestures): void {
    this.interaction?.setGestures(gestures);
    // Reached with Tab while the keys move it
    labelCanvas(this.canvas, this.getGestures().keyboard, this.ariaLabel);
  }

  /** What is drawn under a screen point (CSS pixels), on the relief or standing on it (a roof, a wall, a mesh): its
   * position and its height above the relief, in metres; undefined where nothing was drawn. Read from the last copy of
   * the scene's depth (taken once the camera stops, a pixel every 4 CSS pixels): at once, without waiting for the GPU */
  pickSurface(point: Point): { lonLat: LonLat; height: number } | undefined {
    const hit = this.engine.surface(point[0], point[1]);

    return hit && { lonLat: [hit[0], hit[1]], height: hit[2] };
  }

  /** The height above the relief, in metres, of the top of what stands at a position: a roof, a mesh, 0 on the bare
   * ground; undefined where nothing of the last frame is there, or until measured: the scene is drawn looking down at
   * it after a frame and read back a frame or two later, the answer kept and measured again every 250 ms at most (ask
   * again on the next `render` event) */
  surfaceAt(lonLat: LonLat): number | undefined {
    return this.engine.surfaceAt(lonLat[0], lonLat[1]);
  }

  // ── Overlays and controls ──

  /** Adds a control in a corner of the map; controls stack from the corner inward */
  addControl(control: Control, position: ControlPosition = 'top-right'): this {
    this.overlays.addControl(control, position);

    return this;
  }

  removeControl(control: Control): this {
    this.overlays.removeControl(control);

    return this;
  }

  /** @internal Shows a marker or popup, placed after every frame from now on */
  attachOverlay(item: Positioned, element: HTMLElement): void {
    this.overlays.attach(item, element);
  }

  /** @internal */
  detachOverlay(item: Positioned, element: HTMLElement): void {
    this.overlays.detach(item, element);
  }

  /** @internal Places one overlay now (it moved), without drawing a frame */
  positionOverlay(item: Positioned): void {
    this.overlays.position(item);
  }

  // ── Layers ──

  /** Replaces the basemap and the IGN hillshade, under the other layers (hillshade by default: 0, none). The former
   * names of the Géoplateforme basemaps throw, naming the new ones */
  setBasemap(basemap: Basemap, hillshade = 0): void {
    const name = checkBasemap(basemap);

    this.basemaps.replace(name);
    // Off the Earth, the body's own color
    if (this.earth) this.settings.globeColor = SEA[name];
    this.engine.setGlobeColor(...this.settings.globeColor);
    this.basemaps.addHillshade(hillshade);
    this.credits.changed();
  }

  /** Raster tiles ({z}, {x}, {y} URL; Web Mercator, or reprojected from another `grid`: longitudes and latitudes,
   * Lambert-93, UTM…), over the layers already added */
  addRaster(options: RasterOptions): RasterLayer {
    const { url, opacity = 1, saturation = 1, size, before, ground = true, mask, time, blankTiles } = options;
    const remote = this.workers.remoteReprojection;
    const { loader, caps, minZoom, maxZoom } = rasterSource(options, remote);
    const raster = { url, minZoom, maxZoom, opacity, saturation, size, loader, caps, ground, mask, time, blankTiles };
    // A series in time: the loaders of each time's URL (a grid's, a COG's)
    const sourceFor = time ? (at: string) => rasterSource({ ...options, url: at }, remote) : undefined;
    const layer = new RasterLayer(this, raster, sourceFor);

    this.place(layer, before);
    if (options.attribution) this.credits.set(layer, options.attribution);

    return layer;
  }

  /**
   * A PMTiles archive (v3) read by range requests: a raster layer of its images, or vector tiles drawn with `style` (by
   * default a plain style of the archive's layers) with their labels. Its header decides which unless `kind` says;
   * `url` with or without `pmtiles://`, relative to the page, or a `blob:` URL. `addRaster({ url: 'pmtiles://…' })` and
   * a style source `pmtiles://…` in `vectorTiles` read archives too
   */
  addPmtiles(options: PmtilesOptions): Promise<RasterLayer | VectorTiles> {
    return pmtilesLayer(this, options);
  }

  /** An MBTiles file (#267: tiles carried offline in a SQLite file), read in place by range requests of its URL, its
   * pages as the tiles need them: its images as a raster layer, or its vector tiles drawn with `style` (default a plain
   * style of its layers), as `addPmtiles` */
  addMbtiles(options: MbtilesOptions): Promise<RasterLayer | VectorTiles> {
    return mbtilesLayer(this, options);
  }

  /** A GeoPackage (#267: rasters and features in one SQLite file, the DGIWG profile's), read in place by range requests
   * of its URL: its tile tables as raster layers, each in its own grid and CRS, reprojected; its features through
   * `openGeoPackage(url).features(table)` */
  addGeoPackage(options: GeoPackageOptions): Promise<RasterLayer[]> {
    return geoPackageLayers(this, options);
  }

  /** A NITF file's images (#267: NITF 2.1, uncompressed, JPEG blocks, CADRG and CIB frames), each placed by its corners
   * (IGEOLO, or a frame's coverage section) as a raster layer; the file read whole, its blocks decoded in the workers */
  addNitf(options: NitfOptions): Promise<RasterLayer[]> {
    return nitfLayers(this, options);
  }

  /** Line network colored by a value per node; `layer.setValues` recolors it in one texture upload */
  addNetwork(options: NetworkOptions): NetworkLayer {
    const { nodes, edges, lines, costs, edgeWidths, width = 2, max = NETWORK_MAX, contour = 0, opacity = 1 } = options;
    const {
      halo = 0,
      haloOpacity = NETWORK_HALO_OPACITY,
      ramp,
      unreachedColor = 'rgba(140, 140, 140, 0.25)',
      fade = 0,
    } = options;
    const style = { width, max, contour, opacity, halo, haloOpacity, ramp, unreachedColor, fade };

    validateNetwork(nodes, edges);

    return this.place(new NetworkLayer(this, { nodes, edges, lines }, costs, style, edgeWidths), options.before);
  }

  /**
   * A layer from its description, as an application's configuration gives it: `{ type, ...options }`, the options of
   * the `add…` method of that type (`'lines'` for `addLines`, `'tiles3d'` for `addTiles3d`…); `before` to go under
   * another layer. The layer's `ready` resolves once the map has drawn it
   */
  add<P = Record<string, unknown>>(spec: LayerSpec<P>): Layer {
    const layer = addSpec<P>(this, spec);

    this.#description.added(spec as DescribedLayer, layer);

    return layer;
  }

  /**
   * A layer from its description once what it reads is there, as a JSON description gives it: a feature layer's
   * `data` as the URL of a GeoJSON file too, downloaded first; the layers read from a file or a server
   * (`{ type: 'pmtiles', url }`, `'mbtiles'`, `'geopackage'`, `'nitf'`, `'photo'`) as their `add…` method reads them;
   * the other types as `add`. Resolves with the layer (an archive's raster layer or vector tiles; a GeoPackage's or a
   * NITF file's raster layers)
   */
  async load(spec: DescribedLayer): Promise<Loaded> {
    const loaded = await loadSpec(this, spec);

    this.#description.added(spec, loaded);

    return loaded;
  }

  /**
   * The map's description: the scene's settings and the controls as they were given (`GeoMap.create`, `setSpec`), the
   * camera as it stands, the layers added from a description (`create`, `add`, `load`, `setSpec`) still on the map, as
   * they were given. JSON when what was given is (no function); `GeoMap.create(element, map.toSpec())` makes the same
   * map again. The layers added by their own method (`addLines`…) are not in it
   */
  toSpec(): MapDescription {
    return this.#description.toSpec();
  }

  /**
   * Brings the map to another description, only what changed applied: the scene's settings by their setters (a body
   * stays: another one throws), the camera moved, the controls replaced where they changed, each layer, found again by
   * its `id` (else its place among those of its type), kept, restyled, given its new data or made anew, those no longer
   * described removed, the new ones added, all in the description's order. Resolves once the layers are there
   */
  setSpec(spec: MapDescription): Promise<void> {
    return this.#description.setSpec(spec);
  }

  /** @internal A layer made anew from its description, in the place of `old` in the drawing order (old removed) */
  rebuildLayer<P = Record<string, unknown>>(old: Layer, spec: LayerSpec<P>): Layer {
    const index = this.layers.indexOf(old);
    // The first layer above that goes not with it: its companions are removed with it
    const above = index >= 0 ? this.layers.slice(index + 1).find((l) => !old.companions.includes(l)) : undefined;
    const layer = this.add(spec);

    if (!('before' in spec && spec.before) && index >= 0) layer.moveBefore(above);
    old.remove();

    return layer;
  }

  /**
   * @internal Work the map waits on before it is idle (the vector tiles cut in the workers, uploaded over frames): the
   * engine knows only the tiles it holds, not those coming (an engine made anew holds none until the workers cut them
   * again from their cache, no request on the network meanwhile); a frame once it is done, to tell
   */
  track<T>(work: Promise<T>): Promise<T> {
    this.#working += 1;

    const done = () => {
      this.#working -= 1;
      this.requestRender();
    };

    work.then(done, done);

    return work;
  }

  /** @internal Resolves once the map is idle (everything in view loaded and drawn) */
  whenIdle(): Promise<void> {
    if (this.gone) return Promise.resolve();

    return new Promise((resolve) => {
      const off = this.on('idle', () => {
        off();
        resolve();
      });

      this.frames.requestIdle();
    });
  }

  // <api:features> made by `bun run api` from the Rust declarations: not to edit
  /** Discs from GeoJSON points, styled per feature */
  addCircles<P = Record<string, unknown>>(options: CircleOptions<P>): CircleLayer<P> {
    return this.place(new CircleLayer<P>(this, options.data, circleStyle(options)), options.before);
  }

  /** Filled polygons from GeoJSON (holes included), styled per feature; over the relief they lie on the ground */
  addFills<P = Record<string, unknown>>(options: FillOptions<P>): FillLayer<P> {
    return this.place(new FillLayer<P>(this, options.data, fillStyle(options)), options.before);
  }

  /** Lines from GeoJSON (line strings, and polygon outlines), styled per feature */
  addLines<P = Record<string, unknown>>(options: LineOptions<P>): LineLayer<P> {
    return this.place(
      new LineLayer<P>(this, options.data, lineStyle(options), { altitudeReference: options.altitudeReference }),
      options.before,
    );
  }

  // </api:features>

  /** Volumes between a floor and a ceiling from GeoJSON (#265): polygons as they are, points as circles of a `radius`,
   * lines as corridors of a `width`, each between its floor and ceiling above the ground or the sea (airspace, safety
   * areas, range rings), translucent, hidden by the relief before them, picked; `at` and `along` test a point or a
   * track against them */
  addVolumes<P = Record<string, unknown>>(options: VolumeOptions<P>): VolumeLayer<P> {
    return this.place(
      new VolumeLayer<P>(this, options.data, volumeStyle(options), (lonLat) => this.elevationAt(lonLat)),
      options.before,
    );
  }

  /** The application's fragment shader over the ground (see `GroundOptions`); under `before` if given */
  addGround(options: GroundOptions): GroundLayer {
    return this.place(new GroundLayer(this, options), options.before);
  }

  /** The page's geometry drawn with its own WGSL among the layers, on WebGPU and the WebGL2 fallback alike (see
   * `ShaderLayerOptions`); under `before` if given */
  addShaderLayer(options: ShaderLayerOptions): ShaderLayer {
    return this.place(new ShaderLayer(this, options), options.before);
  }

  /** Polygons raised into blocks with depth (buildings), styled per feature; tiles of them come with `setTile` */
  addExtrusions<P = Record<string, unknown>>(options: ExtrusionOptions<P> = {}): ExtrusionLayer<P> {
    return this.place(
      new ExtrusionLayer<P>(this, options.data, extrusionStyle(options), options.drape),
      options.before,
    );
  }

  /** Text labels from GeoJSON (points, the middle of lines, the center of polygons), placed without overlaps */
  addSymbols<P = Record<string, unknown>>(options: SymbolOptions<P>): SymbolLayer<P> {
    return this.place(new SymbolLayer<P>(this, options.data, symbolStyle(options)), options.before);
  }

  /** @internal The glyphs of the symbol layers, loaded on first use */
  get glyphs(): Glyphs {
    return this.atlases.glyphs;
  }

  /** @internal The icons of the symbol layers: the application's images and the vector basemaps' sprites */
  get icons(): Icons {
    return this.atlases.icons;
  }

  /**
   * An image for the symbol layers' icons (`icon: name`), as MapLibre's `addImage`: its pixels (an image, a canvas,
   * `ImageData`, or RGBA bytes with their size), `pixelRatio` 2 for an image drawn at twice its CSS size; `sdf` for a
   * signed distance field drawn in the `iconColor`; `stretchX`, `stretchY` and `content` for an icon stretched around its
   * text. An image of the same name is replaced
   */
  addImage(
    name: string,
    image: Pixels | (CanvasImageSource & { width: number; height: number }),
    options: ImageOptions = {},
  ): void {
    this.atlases.addImage(name, image, options);
  }

  hasImage(name: string): boolean {
    return this.atlases.hasImage(name);
  }

  removeImage(name: string): void {
    this.atlases.removeImage(name);
  }

  /**
   * Vector tiles with a MapLibre style (OpenFreeMap's Positron by default): `tiles.raster(…)` draws its fills and lines
   * (or a subset) as a raster layer, `tiles.vectors(…)` as geometry, `tiles.labels(…)` its labels.
   * `setBasemap('osm-positron')` draws the basemap with a raster layer and the labels.
   */
  vectorTiles(options: VectorTilesOptions = {}): VectorTiles {
    const tiles = new VectorTiles(this, {
      ...(this.workers.url ? { workerUrl: this.workers.url } : {}),
      ...options,
    });

    // Its workers stop with the map
    this.vectorSets.add(tiles);

    return tiles;
  }

  /** @internal The geometry of a `VectorTiles` (`vectors`), under `before` if given */
  addVectorLayer(before?: Layer): VectorLayer {
    return this.place(new VectorLayer(this), before);
  }

  /** @internal Forgets a destroyed `VectorTiles` */
  dropVectorTiles(tiles: VectorTiles): void {
    this.vectorSets.delete(tiles);
  }

  /**
   * @internal The workers for a `VectorTiles`: the map's shared pool, or a pool of its own (`own`, to stop with it)
   * when it asks for another count or URL
   */
  basemapWorkers(count?: number, url?: string | URL): { pool: BasemapWorkers; own: boolean } {
    return this.workers.pool(count, url);
  }

  /** Adds a layer, under `before` if given */
  private place<L extends Layer>(layer: L, before: Layer | undefined): L {
    this.addLayer(layer);
    if (before) this.moveLayer(layer, before);

    return layer;
  }

  /** Textured meshes in 3D Tiles (photogrammetry, buildings), drawn with depth over the basemap */
  addTiles3d(options: Tiles3dOptions): Tiles3dLayer {
    const {
      url,
      maxScreenSpaceError = 16,
      opacity = 1,
      pointSize,
      color,
      geoid = false,
      facades = false,
      compressTextures = true,
      drape,
      featureColor,
      time,
    } = options;

    // Absolute against the page: the decoding workers resolve its tiles' URIs against it, elsewhere than the page
    const base = typeof document === 'undefined' ? undefined : document.baseURI;
    const absolute = URL.canParse(url, base) ? new URL(url, base).href : url;

    return this.place(
      new Tiles3dLayer(
        this,
        absolute,
        geoid,
        {
          maxScreenSpaceError,
          opacity,
          ...(pointSize !== undefined ? { pointSize } : {}),
          ...(color !== undefined ? { color } : {}),
          ...(featureColor !== undefined ? { featureColor } : {}),
          ...(time !== undefined ? { time } : {}),
        },
        facades,
        drape,
        compressTextures,
      ),
      options.before,
    );
  }

  /**
   * Gaussian splats of one file (a SOG), placed by hand (see `SplatsOptions`): a scene captured in its own axes set at a
   * position on the globe, turned and scaled; drawn as the splats of 3D Tiles are, blended over the scene; under `before`
   * if given
   */
  addSplats(options: SplatsOptions): Tiles3dLayer {
    return this.addTiles3d({
      url: splatsTileset(options),
      ...(options.opacity !== undefined && { opacity: options.opacity }),
      ...(options.before && { before: options.before }),
    });
  }

  /**
   * A point cloud (see `PointCloudOptions`): a COPC file read by range requests (IGN's LiDAR HD…), or 3D Tiles
   * points; with depth; under `before` if given
   */
  addPointCloud(options: PointCloudOptions): PointCloudLayer {
    return this.place(new PointCloudLayer(this, options), options.before);
  }

  /**
   * The grids of a GRIB2 or classic NetCDF file (its URL, or its bytes): a weather or ocean model's fields on grids of
   * longitudes and latitudes, read in a worker by the grid module (loaded with the first file). GRIB2 on a regular
   * latitude/longitude grid, packed simply, in groups or in groups of spatial differences (NOAA's GFS); NetCDF-3 with
   * the CF conventions. `windFields` pairs a wind's components into the fields of `addFlow`
   */
  readGrids(source: string | URL | ArrayBuffer | Uint8Array, options: { signal?: AbortSignal } = {}): Promise<Grid[]> {
    return this.workers.readGrids(source, this.gridUrl, options.signal);
  }

  /** Particles carried by a field of velocities (a wind, a current), their trails animated and colored by speed on
   * the globe and the relief (see `FlowOptions`) */
  addFlow(options: FlowOptions): FlowLayer {
    return this.place(new FlowLayer(this, options), options.before);
  }

  /** A glTF model drawn at positions (see `ModelOptions`), with depth */
  addModels(options: ModelOptions): ModelLayer {
    return this.place(new ModelLayer(this, options), options.before);
  }

  /** Trees at the points of a source that has them (a city's street trees), broadleaved or conifers by their data,
   * scaled to their height (see `TreeOptions`); the conifers on a layer that goes with the one returned */
  addTrees<P = Record<string, unknown>>(options: TreeOptions<P>): ModelLayer {
    return addTrees((o) => this.addModels(o), options);
  }

  /** A photo standing where it was taken, facing its way (see `PhotoOptions`): flat on a frame across its field of
   * view, a 360° one on a band round its camera; resolves once its image is read */
  addPhoto(options: PhotoOptions): Promise<ModelLayer> {
    return addPhoto((o) => this.addModels(o), options);
  }

  /**
   * The grid of a projected CRS over the map (see `CrsGridOptions`): Lambert-93's kilometric grid by default, its lines
   * every round step fitted to the zoom, labelled with their coordinate along the view's west and south edges, made
   * again as the camera stops. `grid.remove()` takes it away
   */
  addCrsGrid(options: CrsGridOptions = {}): CrsGrid {
    return addCrsGrid(this, options);
  }

  /** The MGRS grid (#263): the UTM zones and latitude bands far out, then the 100 km squares named, then their 10 km
   * and 1 km lines labelled with their kilometres; made again as the camera stops */
  addMgrsGrid(options: MgrsGridOptions = {}): MgrsGrid {
    return addMgrsGrid(this, options);
  }

  /** The bearing (degrees) at which a projected CRS's grid north points up at a position (default the view's
   * center): `map.easeTo({ bearing: map.gridNorth('EPSG:2154') })` faces Lambert-93's north */
  gridNorth(crs: CrsLike, lonLat?: LonLat): number {
    return gridNorth(crs, lonLat ?? this.getCamera().center);
  }

  /**
   * Follows a WFS as the camera moves, as iTowns' `WFSSource`: the features of the tiles in view at one level (`zoom`,
   * default 15), each a box asked for, cached and handed to `layer` (`setData`: a fill, line, circle or extrusion
   * layer) as they arrive; the requests of tiles left behind cancelled. The Géoplateforme's by default (`url` for
   * another WFS 2.0 with GeoJSON output). Stops with the layer, or with `stop()`.
   * `map.followWfs(map.addExtrusions({ data: [], height: (p) => p.hauteur ?? 6 }), { typeName: 'BDTOPO_V3:batiment' })`
   */
  followWfs<P = Properties>(layer: FeatureDataLayer<P>, options: FollowWfsOptions): FollowedWfs<P> {
    const followed = followWfs<P>(
      {
        tilesInView: (zoom) => tileTriples(this.engine.vectorTilesInView(zoom, zoom, FOLLOW_REACH, new Uint32Array())),
        onViewChange: (listener) => {
          const offs = [this.on('moveend', listener), this.on('resize', listener), this.on('idle', listener)];

          return () => {
            offs.forEach((off) => {
              off();
            });
          };
        },
      },
      layer,
      options,
    );

    if (layer instanceof Layer) layer.whenRemoved.push(() => followed.stop());

    return followed;
  }

  /**
   * The page's own drawing at its place among the layers, in every frame (see `CustomLayerInterface`): WebGPU with the
   * map's device (`render`), or the page's own WebGL in a canvas the map copies (`renderCanvas`, the WebGL2 fallback
   * too), with the matrices of the frame (`frame.matrixAt`); under `before` if given. A three.js scene: `isard/three`
   */
  addCustomLayer(layer: CustomLayerInterface, options: { before?: Layer } = {}): CustomLayer {
    const custom = new CustomLayer(
      this,
      layer,
      this,
      (lon, lat, altitude) => this.engines.customMatrix(lon, lat, altitude),
      () => this.getCamera(),
    );

    return this.place(custom, options.before);
  }

  // ── Frames ──

  /** Asks for a frame; several calls before the next frame draw it once */
  requestRender(): void {
    this.frames.request();
  }

  /** @internal Whether the map draws in the page's frame `now` (`targetFrameRate`): the layers' own animations step in
   * those only */
  frameDue(now: number): boolean {
    return this.frames.due(now);
  }

  /** @internal Runs `step` every frame until it returns false; replaces the running animation */
  animate(step: Step | undefined): void {
    this.frames.animate(step);
  }

  /** @internal The pointer moved over the map (undefined: it left). Without 'hover' and 'hoverfeature' listeners,
   * nothing is drawn: a still map stays idle under a moving mouse */
  hover(point: Point | undefined): void {
    if (!point) {
      this.frames.hover(undefined);
      this.hoverPick.cancel();

      return;
    }
    if (!this.listeners.has('hover') && !this.listeners.has('hoverfeature')) return;
    this.frames.hover(point);
    this.requestRender();
  }

  private resize(): void {
    if (this.lost) return;

    const { clientWidth: width, clientHeight: height } = this.canvas;
    const ratio = Math.min(window.devicePixelRatio || 1, this.quality.pixelRatio);

    this.canvas.width = Math.round(width * ratio);
    this.canvas.height = Math.round(height * ratio);
    this.engine.resize(width, height, ratio);
    this.overlays.size = [width, height];
    this.emit('resize', { width, height });
    // Draw at once: a resized canvas is cleared, waiting one frame would flash
    this.frames.drawNow();
  }

  destroy(): void {
    [...this.inScene].forEach((item) => {
      item.remove();
    });
    if (this.gone) return;
    this.gone = true;
    // A context restored later rebuilds nothing
    this.unwatchContext();

    const camera = this.getCamera();

    this.frames.stop();
    this.clock.stop();
    this.hoverPick.cancel();
    this.basemaps.destroy();
    [...this.vectorSets].forEach((tiles) => {
      tiles.remove();
    });
    this.vectorSets.clear();
    this.workers.terminate();
    this.unwatchRatio();
    this.unwatchRules();
    this.resizeObserver.disconnect();
    this.interaction?.destroy();
    this.engines.destroy();
    // Custom layers free their GPU objects, models their data, while the device is there
    this.stack.dispose();
    this.engine.free();
    // Work still under way (labels being shaped, tiles arriving, timers) may call the engine after this: it finds one
    // that does nothing, and nothing is drawn again
    this.#engine = destroyedEngine(camera);
    // Glyph ranges still arriving upload to it, not to the freed engine
    this.atlases.attach(this.#engine);
    this.lost = true;
    this.overlays.destroy();
    this.listeners.clear();
  }
}
