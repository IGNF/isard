/**
 * The map: canvas, camera, layers, events, overlays, credits and the frame loop. Frames are drawn on demand only: an
 * idle map costs nothing. Hover events are coalesced to one per frame, so the values computed for a mouse position are
 * drawn in the same frame. The engine's loading is in engine-loader.ts, its settings from the options in settings.ts
 * (the camera's flights are the engine's navigation's); the parts of the map with a state of their own (the drawing
 * order of the layers, the overlays and controls, the frame loop, the hover picking, the workers…) in map/.
 */

import { ClipVolumeHandles } from './analysis/clip-volume.ts';
import { type LineOfSight, restoreSights } from './analysis/sight.ts';
import { BasemapLayers } from './cartography/basemap-layers.ts';
import { seaOf } from './cartography/basemaps.ts';
import { withPreset } from './cartography/geoplateforme.ts';
import { Glyphs } from './cartography/glyphs.ts';
import { Icons, type Pixels, readPixels } from './cartography/icons.ts';
import { VectorTiles } from './cartography/vectortiles.ts';
import type { GeometryKind } from './data/columns.ts';
import type { Feature, Properties } from './data/features.ts';
import type { FeatureFileRead, FeatureFileSource } from './data/files.ts';
import { moduleUrl, setModules } from './decoding/task-modules.ts';
import type { TaskPool } from './decoding/task-pool.ts';
import {
  assetUrl,
  destroyedEngine,
  destroyedModel,
  type EngineClass,
  engineUrl,
  gridUrl,
  loadEngine,
  lostEngine,
  preparePageDecoder,
  requireWebGpu,
  vectorTilesUrl,
} from './engine-loader.ts';
import { SymbolLayer } from './generated/cartography/symbols.ts';
import { ModelLayer } from './generated/city/models.ts';
import { type CrsLike, getCrs } from './generated/geodesy/geodesy.ts';
import { addSpec, type LayerSpec } from './generated/map/layer-descriptions.ts';
import { checkBasemap, type QualitySettings, qualitySettings } from './generated/map/module.ts';
import { GeoMapApi } from './generated/map.ts';
import type {
  CustomLayerOptions,
  FollowWfsOptions,
  ImageOptions,
  MapDescription,
  VectorTilesOptions,
} from './generated/types.ts';
import { LayerRank, MapChange, MapModel } from './generated/wasm/isard_map.js';
import type { Camera, Engine, LabelAtlases, PickHit } from './generated/wasm/isard_webgpu.js';
import { arrange, arrangeOne } from './layers/arrange.ts';
import { CustomLayer, type CustomLayerInterface } from './layers/custom.ts';
import { type Layer, layersGiven } from './layers/layers.ts';
import { AttributionControl } from './map/attribution-control.ts';
import { createCanvas, labelCanvas, watchPixelRatio } from './map/canvas.ts';
import { checkListener } from './map/check-listener.ts';
import { Clock } from './map/clock.ts';
import type { Control, ControlPosition } from './map/control.ts';
import { Credits } from './map/credits.ts';
import { makeControls, type Widgets, widgetsModule } from './map/described-controls.ts';
import { DescriptionState } from './map/description-state.ts';
import { MapEngines } from './map/engines.ts';
import { MapListeners } from './map/events.ts';
import { type FailedSource, MapFailures, type SayFailure } from './map/failures.ts';
import { type FollowedLayer, type FollowedWfs, WfsFollow } from './map/follow.ts';
import { FrameLoop, type Step } from './map/frame-loop.ts';
import { DEFAULT_GESTURES, Interaction, NO_GESTURES } from './map/gestures.ts';
import { HoverPick, type HoverPicking, pickOnce } from './map/hover-pick.ts';
import type { InScene, SceneHost } from './map/in-scene.ts';
import { type DescribedLayer, type Loaded, loadAll, loadSpec } from './map/layer-spec.ts';
import { mapModule } from './map/module.ts';
import { OverlayHost, type Positioned } from './map/overlay-host.ts';
import { record, reportReader } from './map/report.ts';
import { type MapXRSession, startXR, type XROptions, xrSupported } from './map/xr.ts';
import { setServicesUrl } from './services/module.ts';
import { DEFAULTS, defaultBasemap, mapSettings, planeCode, rgb, type Settings, terrainSettings } from './settings.ts';
import type {
  Basemap,
  ClipVolume,
  FeatureHit,
  Filled,
  FollowOptions,
  GeoMapOptions,
  Gestures,
  MapEvents,
  MapGpuTimings,
  MapMemory,
  MapReport,
  MapReportOptions,
  PickOptions,
  Point,
  Quality,
  TerrainModel,
  TerrainOptions,
} from './types.ts';
import { touchScreen } from './util/device.ts';
import { report } from './util/report.ts';
import { onRequestRules, sendRules } from './util/requests.ts';

export type { LayerSpec } from './generated/map/layer-descriptions.ts';

/** Where a map of the Earth opens without a camera given: Saint-Mandé, the IGN's home, its streets in view; of another
 * body, all of it */
const EARTH_START: Camera = { center: [2.4246, 48.8457], zoom: 13, pitch: 0, bearing: 0 };
const BODY_START: Camera = { center: [0, 0], zoom: 2, pitch: 0, bearing: 0 };

/** The least GPU memory budget a lost device leaves the map (bytes, `lighten`) */
const MIN_MEMORY = 64 * 2 ** 20;

/** The layers by their id when a pick is asked, and their features as numbered then (`Layer.numbering`): the answer comes
 * a frame or two later, after other data maybe, which gives a layer other features, or another id */
type Asked = ReadonlyMap<number, { layer: Layer; numbered: ReturnType<Layer['numbering']> }>;

/** The element of the page a map is given, by itself or by its `id` */
const containerOf = (given: HTMLElement | string): HTMLElement => {
  const element = typeof given === 'string' ? document.getElementById(given) : given;

  if (!element?.ownerDocument) {
    const what = typeof given === 'string' ? `no element of the page has the id "${given}"` : `${given} given`;

    throw new TypeError(`isard: GeoMap.create needs the element the map fills, or its id: ${what}`);
  }

  return element;
};

/** A layer whose picked features come back with their properties (lines, circles, fills, extrusions, 3D Tiles…) */
const hasFeatures = (layer: Layer): layer is Layer & { featureAt(index: number, node?: number): Feature | undefined } =>
  'featureAt' in layer && typeof layer.featureAt === 'function';

/** The parts of a frame by their code in the engine's GPU timings (`Engine.gpuTimings`) */
const GPU_PARTS = ['backdrop', 'ground', 'layer', 'shadows', 'panorama', 'viewshed', 'projectors', 'effects'] as const;

/** A map (see `GeoMap.create`); layers take it as their host */
export class GeoMap extends GeoMapApi {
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
  /** @internal The map kept across the engines (the map module's): the layers' drawing order and ranks, each layer
   * under its id there; the clock; the sun */
  protected model: MapModel;
  /** The layers on the map by their id in `model`; a layer whose creation failed stays, not in the engine */
  readonly #layers = new Map<Layer, number>();
  /** The layers in drawing order (`layers`), undefined once the order changed */
  #ordered: readonly Layer[] | undefined;
  /** Layers are being moved together (`reorderLayers`): the engine is given the order at the end */
  #reordering = false;
  /** The order changed while layers were moved together */
  #orderToSend = false;
  /** The basemap and the hillshade */
  private readonly basemaps: BasemapLayers;
  /** The glyphs and icons of the symbol layers, made on first use */
  #glyphs: Glyphs | undefined;
  #icons: Icons | undefined;
  /** The glyph and icon atlases of the engine lost, for the next one (`takeAtlases`) */
  private lostAtlases: LabelAtlases | undefined;
  /** The map's option `glyphs` */
  private readonly glyphsUrl: string | undefined;
  private readonly container: HTMLElement;
  /** The canvas in the container, the markers and popups over it, the controls in its corners */
  private readonly overlays: OverlayHost;
  /** @internal */
  protected readonly settings: Settings;
  /** The folder its files are served from (`GeoMapOptions.assetsUrl`), for a map made beside it (a minimap) */
  readonly assetsUrl: string | URL | undefined;
  /** @internal Where the workers load the grid module from (`isard_grid_bg.wasm`) */
  readonly gridUrl: string;
  /** @internal Where the page loads the coordinate grids module from (`isard_coordinate_grids_bg.wasm`) */
  readonly coordinateGridsUrl: string | URL;
  /** The GPU is lost (the WebGPU device), or the map destroyed: nothing is drawn until a new engine is there */
  #lost = false;
  private gone = false;
  private readonly listeners = new MapListeners();
  /** What it could not load (the `error` event) */
  private readonly failures = new MapFailures(this.listeners);
  /** @internal The map's clock (`setTime`, `play`): the time the layers that follow it show */
  readonly clock: Clock;
  /** Frames drawn on demand, with their events */
  private readonly frames: FrameLoop;
  private readonly resizeObserver: ResizeObserver;
  private readonly interaction: Interaction | undefined;
  /** The map is of the Earth: a basemap by default */
  private readonly earth: boolean;
  /** Credits of the raster layers that have some, and the attribution controls told when they change */
  private readonly credits = new Credits();
  /** The picking for 'hoverfeature', its answer emitted on a later frame */
  private readonly hoverPick = new HoverPick(
    () => this.engine,
    () => {
      const asked = this.asked();

      return (result) =>
        this.emit('hoverfeature', {
          point: [result.x, result.y],
          lonLat: result.lonLat,
          hit: result.hit && this.featureHit(result.hit, asked, [result.x, result.y]),
        });
    },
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

  /** Loads the engine (once per page) and creates a map filling `container`: an element, or its `id` */
  static async create(container: HTMLElement | string, given: GeoMapOptions = {}): Promise<GeoMap> {
    // Before anything is downloaded or created
    const element = containerOf(container);
    const options = withPreset(given);

    if (options.basemap !== undefined) checkBasemap(options.basemap);
    if (options.background !== undefined) rgb(options.background);

    // The engine on wgpu through WebGPU (#146), the only renderer: said once here where the browser has none, before
    // the engine is downloaded
    await requireWebGpu();

    preparePageDecoder(options);
    const [bindings, widgets] = await Promise.all([
      loadEngine(engineUrl(options)),
      options.controls?.length ? widgetsModule.load() : undefined,
    ]);
    const map = new GeoMap(element, options, bindings.Engine);

    try {
      await map.start(options, widgets);
      map.failures.created();
    } catch (error) {
      // An option the engine refuses, no device, controls that cannot be made: nothing of the map stays in the page
      map.destroy();
      throw error;
    }

    // A profiling script's page (`window.__isardProfile` set before isard loads): its maps, to time
    if (Reflect.get(globalThis, '__isardProfile')) {
      const maps: unknown = Reflect.get(globalThis, '__isardMaps');

      Reflect.set(globalThis, '__isardMaps', [...(Array.isArray(maps) ? maps : []), map]);
    }

    return map;
  }

  /** Its controls, its engine made, then its description's `layers`. What may refuse an option is here, not in the
   * constructor: a map half made has no one to destroy it */
  private async start(options: GeoMapOptions, widgets: Widgets | undefined): Promise<void> {
    const layers = options.layers ?? [];

    if (options.sun) this.setSun(options.sun);
    this.addControls(options, widgets);
    // Its device asked for: the map started on a placeholder meanwhile, its layers created on the engine once it is
    // there (as after a device loss)
    this.adopt(await this.engines.create(this.canvas, () => this.requestRender(), this.settings));
    // In their order; one that cannot be read or made is left out and told, the map up with the others
    const loaded = await loadAll(this, layers, (error, place) => {
      this.failed(error, { id: layers[place]?.id ?? `layers[${place}]` });
    });

    layers.forEach((spec, i) => {
      const done = loaded[i];

      if (done) this.#description.added(spec, done);
    });
  }

  private constructor(container: HTMLElement, options: GeoMapOptions, engineClass: EngineClass) {
    super();
    mapModule();
    this.model = new MapModel(options.time);
    this.model.setQuality(options.quality ?? DEFAULTS.quality);
    this.#quality = this.drawnQuality();
    this.engines = new MapEngines(engineClass, options, () => this.quality);

    // The page reads tile archives (`pmtiles://`, `mbtiles://`: their header, a raster layer's tiles) through the
    // archives module, loaded from beside the vector tiles module: the first map's
    if (!moduleUrl('vectorTiles')) setModules({ vectorTiles: vectorTilesUrl(options) });
    this.gridUrl = gridUrl(options);
    this.coordinateGridsUrl = assetUrl('isard_coordinate_grids_bg.wasm', undefined, options.assetsUrl);
    this.assetsUrl = options.assetsUrl;
    // The services' module in the map's assets too: a service asked from this page loads it there. A map given no
    // assets leaves the page's as another map set them
    if (options.assetsUrl) setServicesUrl(assetUrl('isard_services_bg.wasm', undefined, options.assetsUrl));

    this.basemaps = new BasemapLayers(this);
    this.container = container;
    this.canvas = createCanvas();
    this.glyphsUrl = options.glyphs;
    this.earth = (options.body ?? 'earth') === 'earth';
    this.settings = mapSettings(options, this.earth, this.engines.cogTile);
    this.overlays = new OverlayHost(container, this.canvas, this);
    this.frames = new FrameLoop(
      {
        engine: () => this.engine,
        camera: () => this.getCamera(),
        // Nothing drawn in its page without a device, nor during an immersive session (its own frames draw)
        lost: () => this.#lost || this.#immersive,
        interacting: () => this.interaction?.active === true,
        // A still map not yet sharp again is not idle: a page that waits for 'idle' to read the canvas reads it sharp
        working: () => this.#working > 0 || this.#sharpening !== undefined,
        starting: (now, pageMs) => this.adaptQuality(now, pageMs),
        drawn: (hovered) => {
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

    this.clock = new Clock(
      this.model,
      (changes) => this.changed(changes),
      (now) => this.frames.flush(now),
      (now) => this.frames.due(now),
    );
    // The model layers placed at the map's time, all in one call, before the listeners (`follow`) read them
    this.clock.watch((time) => this.#engine.setMapTime(time));
    this.clock.watch(() => this.timeChanged());

    const start = this.earth ? EARTH_START : BODY_START;

    this.setCamera({ ...start, ...options });
    this.setBasemap(options.basemap ?? defaultBasemap(this.earth), options.hillshade ?? 0);
    this.resizeObserver = new ResizeObserver(() => this.resize());
    this.resizeObserver.observe(container);
    // The frames the quality 'auto' measures (`setQuality` may ask for it later) are those of a move
    this.on('movestart', () => {
      this.movingNow = true;
      this.stopSharpening();
    });
    this.on('moveend', () => {
      this.movingNow = false;
      this.sharpenSoon();
    });
    this.unwatchRatio = watchPixelRatio(() => this.resize());
    this.resize();

    this.interaction = (options.interactive ?? true) ? new Interaction(this, options.gestures) : undefined;
    this.ariaLabel = options.ariaLabel ?? 'Map';
    labelCanvas(this.canvas, this.getGestures().keyboard, this.ariaLabel);
  }

  /** The credits, unless the description's controls place them, and these controls */
  private addControls(options: GeoMapOptions, widgets: Widgets | undefined): void {
    const attribution = options.attributionControl ?? true;
    const controls = options.controls ?? [];
    const credits =
      attribution !== false && !controls.some((spec) => spec.type === 'attribution')
        ? new AttributionControl(attribution === true ? {} : attribution)
        : undefined;

    if (credits) this.addControl(credits, 'bottom-right');

    const described = makeControls(widgets, controls);

    described.forEach(({ control, position }) => {
      this.addControl(control, position);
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

  /** @internal The engine (replaced after a device loss) */
  get engine(): Engine {
    return this.#engine;
  }

  /** Layers in drawing order (bottom first), read from `model` again only after the order changed (`orderChanged`):
   * the hover's picking and every frame's credits read them */
  private get layers(): readonly Layer[] {
    if (!this.#ordered) {
      const byId = new Map([...this.#layers].map(([layer, id]) => [id, layer]));

      this.#ordered = Array.from(this.model.ids(), (id) => byId.get(id)).filter((layer) => layer !== undefined);
    }

    return this.#ordered;
  }

  /** The layers the application sees, in drawing order: those that work for another (`Layer.worksFor`) left out */
  private get listed(): readonly Layer[] {
    return this.layers.filter((layer) => !layer.worksFor);
  }

  /** Gives the engine the layers' order (`model`), after each change of it or of an engine id */
  private sendOrder(): void {
    const ids = this.layers.filter((layer) => layer.id >= 0).map((layer) => layer.id);

    this.#engine.setLayerOrder(Uint32Array.from(ids));
  }

  /** The layers' order changed in `model`: read again, and given to the engine now or at the end of `reorderLayers` */
  private orderChanged(): void {
    this.#ordered = undefined;
    if (this.#reordering) this.#orderToSend = true;
    else this.sendOrder();
  }

  /** Moves the layers as `move` does, the engine given the order once at the end instead of once a layer */
  private reorderLayers(move: () => void): void {
    // Within another reordering: the order sent at the end of that one
    if (this.#reordering) {
      move();

      return;
    }
    this.#reordering = true;
    try {
      move();
    } finally {
      this.#reordering = false;
      if (this.#orderToSend) this.sendOrder();
      this.#orderToSend = false;
    }
  }

  /** WebGPU devices lost so far: each one makes the next engine lighter (`lighten`) */
  #losses = 0;

  /** An immersive session runs (`enterXR`): the map's own frames paused */
  #immersive = false;

  /** That session, until it ends */
  #xrSession: MapXRSession | undefined;

  /**
   * Shows the map in an immersive session: in a headset (`'immersive-vr'`), or laid in the room (`'immersive-ar'`), as
   * `options` places it (a point of the map at the room's origin, its scale, its heading). Drawn through WebGPU where
   * the browser binds WebXR to it (`XRGPUBinding`). The map's own frames pause meanwhile; `end()` gives them back.
   * Rejects without WebXR, without `XRGPUBinding` or the session refused (it must start from a user's gesture: a
   * click)
   */
  async enterXR(mode: 'immersive-vr' | 'immersive-ar', options: XROptions = {}): Promise<MapXRSession> {
    const drawnBy = this.engine;
    const session = await startXR(
      {
        engine: () => this.engine,
        center: () => this.getCamera().center,
        elevationAt: (lonLat) => this.elevationAt(lonLat),
        featureAt: (hit) => this.featureHit(hit, this.asked()),
        pause: (paused) => {
          if (paused) this.frames.runWaiting();
          this.#immersive = paused;
          if (!paused) this.requestRender();
        },
      },
      mode,
      options,
    );

    this.#xrSession = session;
    void session.ended.then(() => {
      if (this.#xrSession === session) this.#xrSession = undefined;
    });
    // The map destroyed, or its GPU lost, while the session started
    if (this.gone || this.engine !== drawnBy) this.endXR();

    return session;
  }

  /** Ends the immersive session, if one runs: its device goes with the map or the engine drawing it */
  private endXR(): void {
    void this.#xrSession?.end();
  }

  /** Whether this browser offers immersive sessions of `mode` that the map can draw (`enterXR`): WebXR bound to
   * WebGPU (`XRGPUBinding`) */
  static xrSupported(mode: 'immersive-vr' | 'immersive-ar'): Promise<boolean> {
    return xrSupported(mode);
  }

  /** The GPU is lost: nothing drawn, the engine dropped (`dropLostEngine`) */
  private gpuLost(): void {
    this.#lost = true;
    this.endXR();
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
    void engine.gpuDevice()?.lost.then(({ reason, message }) => {
      if (this.gone || this.#engine !== engine) return;
      this.gpuLost();
      this.lighten();
      void this.restore({ reason, message, losses: this.#losses });
    });
  }

  /**
   * After a device lost, the next engine lighter, the same scene then holding less (a phone whose WebGPU keeps losing
   * its device: Safari's GPU process taking its memory back): the low quality (one pixel a CSS pixel, no sun's
   * shadows, one worker, fewer tiles far away) and half the GPU memory budget, halved again at each loss
   */
  private lighten(): void {
    this.#losses += 1;
    this.settings.memory = Math.max(MIN_MEMORY, this.settings.memory / 2);
    if (this.model.setQuality('low')) this.applyQuality();
  }

  /**
   * The device is lost: its engine freed at once, the map's calls going to one that does nothing until `restore`
   * builds the next. The old engine's GPU objects went with the device; its 3D Tiles downloads stop
   */
  private dropLostEngine(): void {
    this.hoverPick.cancel();

    const camera = this.getCamera();

    // The effects and the WFS followed let go of it before it is freed: none calls it after (each attached again to the
    // next)
    this.inScene.forEach((item) => {
      item.drop();
    });
    // Its atlases go to the next engine: the places of the glyphs and icons given so far stay valid there
    this.lostAtlases = this.#engine.takeAtlases();
    this.#engine.free();
    this.#engine = lostEngine(camera);
  }

  /**
   * After the GPU lost: a new engine with the same camera, settings and layers (same handles, same order), made
   * asynchronously and adopted once there; then `gpulost`, `restored` saying whether the map is drawn again. WebGPU
   * giving no new device (an adapter refused): reported once, the map left blank, those waiting for it to be idle told
   */
  private async restore(loss: Omit<MapEvents['gpulost'], 'restored'>): Promise<void> {
    if (this.gone) return;

    const engine = await this.engines
      .create(this.canvas, () => this.requestRender(), this.settings, report)
      .catch((error: unknown) => {
        const failure = new Error('isard: no new WebGPU device after the GPU was lost, the map left blank', {
          cause: error,
        });

        this.#leftBlank = failure;
        report(failure);
        // No frame will come to tell them the map is idle
        this.#idleWaits.forEach((done) => {
          done(failure);
        });
      });

    if (!engine) {
      this.emit('gpulost', { ...loss, restored: false });

      return;
    }
    this.adopt(engine);
    if (this.gone) return;
    console.warn(`isard: the GPU device was lost (${loss.reason}: ${loss.message}), the map made again, lighter`);
    this.emit('gpulost', { ...loss, restored: true });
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
    const eye = this.getFirstPerson();
    // The atlases of the engine before (none for the first one, a stand-in)
    const atlases = this.lostAtlases ?? this.#engine.takeAtlases();

    this.lostAtlases = undefined;
    this.#engine.free();
    this.#engine = engine;
    this.listenToFailures(engine);
    this.giveSettings();
    if (atlases) engine.adoptAtlases(atlases);
    // The vector basemaps' sprites, after the atlases: those the old engine handed over keep their places
    this.icons.attach(engine);
    this.#lost = false;
    this.watchDevice(engine);
    // Still timed (profiling)
    if (this.gpuTiming) engine.setGpuTiming(true);
    this.setCamera(camera);
    engine.setMapTime(this.clock.time);
    // The relief's credits, read by the new engine from the settings
    this.credits.changed();
    this.reattach();
    // A street-level eye stays one in the new engine
    if (eye) this.setFirstPerson(eye);
    this.inScene.forEach((item) => {
      item.attach(this.engine);
    });
    restoreSights(this, report);
    this.sendKept(report);
    this.applySun();
    this.resize();
    this.requestRender();
  }

  /** Tells what `engine`'s layers and relief could not load, once the engine is done with its call: it is busy while it
   * tells, and a listener may call it */
  private listenToFailures(engine: Engine): void {
    engine.setFailureListener((id, message, url) => {
      queueMicrotask(() => {
        if (this.#engine !== engine) return;

        const layer = id === 0 ? undefined : this.layers.find((l) => l.id === id);

        // Removed meanwhile: nobody waits for it
        if (id !== 0 && !layer) return;
        this.failed(new Error(message), {
          layer: layer?.worksFor ?? layer,
          source: id === 0 ? 'terrain' : undefined,
          url,
        });
      });
    });
  }

  /** @internal Tells that something could not be loaded: the `error` event, else the console (`say`). Nothing for a
   * layer removed meanwhile: nobody waits for it */
  failed(error: unknown, what: FailedSource = {}, say?: SayFailure): void {
    if (!this.gone && !what.layer?.removed) this.failures.tell(error, what, say);
  }

  /**
   * The settings kept, given to the new engine. An atmosphere set while the device was lost met no engine to refuse it:
   * one that is not valid is reported and left out here, the map drawn again without it
   */
  private giveSettings(): void {
    try {
      this.sendSettings();
    } catch (error) {
      if (!this.#lost) throw error;
      report(error);
      this.settings.atmosphere = undefined;
      this.sendSettings();
    }
  }

  /** Creates the layers in the new engine, in their order; a layer that fails is told and left out */
  private reattach(): void {
    const layers = this.layers;

    // No layer refers to an id of the old engine while the others are created
    layers.forEach((layer) => {
      layer.forgetEngine();
    });
    layers.forEach((layer) => {
      try {
        layer.attach(this.#engine);
      } catch (error) {
        this.failed(error, { layer }, report);
      }
    });
    this.sendOrder();
    // Links between layers, once every layer has its new id (buildings colored by a network above them)
    layers.forEach((layer) => {
      if (layer.id < 0) return;
      try {
        layer.relink(this.#engine);
      } catch (error) {
        report(error);
      }
    });
  }

  /** @internal Forgets a removed layer; nothing to do once the map is destroyed, its layers and their order freed */
  detach(layer: Layer): void {
    if (this.gone) return;

    const id = this.#layers.get(layer);

    if (id !== undefined) this.model.remove(id);
    this.#layers.delete(layer);
    this.#ordered = undefined;
    this.credits.forget(layer);
  }

  /** @internal The layer is on the map */
  hasLayer(layer: Layer): boolean {
    return !this.gone && this.#layers.has(layer);
  }

  /** Refuses what would add something to a destroyed map (`destroy`) */
  private checkAlive(): void {
    if (this.gone) throw new Error('isard: the map was destroyed');
  }

  /** Refuses a `before` that is not on the map: the layer would go over all, the labels too */
  private checkBefore(before: Layer | undefined): void {
    if (before && !this.#layers.has(before)) {
      throw new Error('isard: before: a layer of this map expected (removed, of another map, or not a layer)');
    }
  }

  /** Creates the layer in the engine, then puts it on the map: a layer whose creation throws is not kept */
  private addLayer<L extends Layer>(layer: L): L {
    try {
      layer.attach(this.engine);
    } catch (error) {
      // The layer of its mask's polygons, on the map before it
      layer.companions.forEach((companion) => {
        companion.remove();
      });
      layer.end();
      throw error;
    }

    const id = this.model.add();

    this.#layers.set(layer, id);
    // The application's labels over all the others; another layer goes under the labels
    if (layer instanceof SymbolLayer) this.model.setRank(id, LayerRank.Labels);
    // On top of all, the layer is where the engine created it: the order kept, the engine told nothing
    if (this.model.isOnTop(id)) this.#ordered = this.#ordered && [...this.#ordered, layer];
    else this.orderChanged();
    this.requestRender();

    return layer;
  }

  /** @internal Keeps a layer above the layers added after it (they go under it), as the labels of a basemap */
  keepOnTop(layer: Layer): void {
    this.changeOrder(layer, (id) => {
      this.model.setRank(id, LayerRank.KeptOnTop);
    });
  }

  /** @internal Moves a layer under `before`, or on top of all */
  moveLayer(layer: Layer, before: Layer | undefined): void {
    const under = before && this.#layers.get(before);

    this.changeOrder(layer, (id) => {
      this.model.moveLayer(id, under);
    });
    this.requestRender();
  }

  /** @internal Moves layers, in their present order, under `before` and what is drawn with it (the rasters of a vector
   * basemap's style, under its vectors), or on top of all */
  moveLayers(layers: readonly Layer[], before: Layer | undefined): void {
    if (this.gone) return;
    this.checkBefore(before);

    const moved = new Set(layers);
    const over = new Set(before?.group);
    const order = this.layers;
    const under = order.find((layer) => over.has(layer) && !moved.has(layer));

    this.reorderLayers(() => {
      order
        .filter((layer) => moved.has(layer))
        .forEach((layer) => {
          this.moveLayer(layer, under);
        });
    });
  }

  /** @internal Puts `wanted` (bottom first) in that order, those already in it left where they are */
  arrangeLayers(wanted: readonly Layer[]): void {
    this.reorderLayers(() => {
      arrange(this.layers, wanted);
    });
  }

  /** @internal Puts one layer between those declared around it, no other moved */
  arrangeLayer(layer: Layer, around: { below?: Layer | undefined; above?: Layer | undefined }): void {
    this.reorderLayers(() => {
      arrangeOne(this.layers, layer, around);
    });
  }

  /** @internal Moves a layer under all the others (the basemap, the hillshade) */
  moveLayerToBottom(layer: Layer): void {
    this.changeOrder(layer, (id) => {
      this.model.moveToBottom(id);
    });
  }

  /** @internal See `LayerHost.replaceLayer` */
  replaceLayer(_layer: Layer, old: number): void {
    this.#engine.removeLayer(old);
    this.sendOrder();
  }

  /** Changes the order of a layer on the map by its id in `model`, then gives the engine the new order */
  private changeOrder(layer: Layer, change: (id: number) => void): void {
    const id = this.#layers.get(layer);

    if (id === undefined) return;
    change(id);
    this.orderChanged();
  }

  // ── Events ──

  /** Listens to an event; returns the function that stops listening */
  on<K extends keyof MapEvents>(type: K, listener: (event: MapEvents[K]) => void): () => void {
    checkListener(type, listener);

    const off = this.listeners.on(type, listener);

    if (type === 'error') this.failures.listened();

    return off;
  }

  /** @internal Calls the listeners; one that throws is reported and does not stop the others nor the frame */
  emit<K extends keyof MapEvents>(type: K, event: MapEvents[K]): void {
    this.listeners.emit(type, event);
  }

  // ── Camera ──

  /** What its quality draws (the level the map module's `MapModel` keeps, `setQuality`) */
  #quality: QualitySettings;
  private movingNow = false;
  /** The timer that draws the still map sharp again, after a move drawn with fewer pixels */
  #sharpening: ReturnType<typeof setTimeout> | undefined;

  /** @internal See `LayerHost.lost` */
  get lost(): boolean {
    return this.#lost;
  }

  /** @internal What its quality draws */
  get quality(): QualitySettings {
    return this.#quality;
  }

  /** @internal What `setQuality` does: the level kept by the map module, the page following a change */
  protected sendQuality(quality: Quality | 'auto'): void {
    if (this.model.setQuality(quality)) this.applyQuality();
  }

  /** @internal What `setTargetFrameRate` does */
  protected sendTargetFrameRate(rate: number | undefined): void {
    this.frames.setTargetFrameRate(rate);
    this.requestRender();
  }

  /** What the map module's quality draws now: its level's settings, at the pixel ratio 'auto' may lower for a move */
  private drawnQuality(): QualitySettings {
    return { ...qualitySettings(this.model.quality(), touchScreen()), pixelRatio: this.model.pixelRatio() };
  }

  /** The page following the quality the map module now keeps */
  private applyQuality(): void {
    this.#quality = this.drawnQuality();
    this.resize();
    this.followLevel();
  }

  /** A frame starts: under 'auto', it is drawn at the quality the last ones ask for. The canvas is sized before the
   * frame that fills it: sized after, it would be drawn twice */
  private adaptQuality(now: number, pageMs: number): void {
    const { interval } = this.frames;
    const change = this.model.qualityFrame(now, this.movingNow, interval, pageMs, window.devicePixelRatio || 1);

    if (change === undefined) return;
    this.#quality = this.drawnQuality();
    this.sizeCanvas();
    if (change === 'level') this.followLevel();
  }

  /** The map stands still: drawn sharp again after a short rest */
  private sharpenSoon(): void {
    const delay = this.model.sharpenDelay();

    if (delay === undefined) return;
    this.stopSharpening();
    this.#sharpening = setTimeout(() => {
      this.#sharpening = undefined;
      this.model.sharpen();
      this.#quality = this.drawnQuality();
      if (this.#lost) return;
      this.sizeCanvas();
      // Now: a resized canvas is cleared
      this.frames.drawNow();
    }, delay);
  }

  private stopSharpening(): void {
    clearTimeout(this.#sharpening);
    this.#sharpening = undefined;
  }

  /** The sun's shadows and the layers' detail at the level of quality now drawn, and its event */
  private followLevel(): void {
    const quality = this.model.quality();

    this.applySun();
    this.layers.forEach((layer) => {
      layer.qualityChanged();
    });
    this.emit('quality', { quality });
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
      const at = layer.getInstancePosition(index);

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

  // ── Time ──

  /** @internal What a change of the map module's object changed (`MapModel`'s answers): the time told (the layers
   * following it, the `'time'` event), the sun's light given to the engine */
  protected changed(changes: number): void {
    if (changes & MapChange.Time) this.clock.tell();
    if (changes & MapChange.Sun) this.applySun();
  }

  /** The time changed, or the clock started or stopped: the listeners told */
  private timeChanged(): void {
    this.emit('time', { time: new Date(this.clock.time), playing: this.clock.playing });
  }

  /** The effects and the followed WFS, given again to a new engine */
  private readonly inScene = new Set<InScene>();
  /** @internal The lines of sight drawn, given again to a new engine */
  readonly sightLines = new Set<LineOfSight>();
  /** @internal What the effects need of the map */
  protected readonly scene: SceneHost = {
    requestRender: () => this.requestRender(),
    forget: (item) => this.inScene.delete(item),
  };

  /** @internal An effect given to the engine, and to each new one */
  protected addToScene<T extends InScene>(item: T): T {
    this.checkAlive();
    item.attach(this.engine);
    this.inScene.add(item);
    this.requestRender();

    return item;
  }

  /** The sun's light over the map's center (`setSun`), given to the engine: at a sun's change, the quality's, an
   * engine made anew */
  private applySun(): void {
    const [lon, lat] = this.getCamera().center;
    const [azimuth = Number.NaN, altitude = Number.NaN, opacity = 0, night = 0] = this.model.sunLight(
      lon,
      lat,
      this.quality.shadows,
    );

    this.engine.setSun(azimuth, altitude, opacity, night);
    this.requestRender();
  }

  /** The clipping volume's handles over the map, while it has them */
  private clipHandles: ClipVolumeHandles | undefined;

  /** @internal `setClipVolume`: the volume's handles over the map, made, moved to it or taken off */
  protected clipVolumeChanged(volume: ClipVolume | undefined): void {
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

  private addClipHandles(volume: ClipVolume): ClipVolumeHandles {
    const handles = new ClipVolumeHandles(
      {
        engine: () => this.engine,
        unproject: (point) => this.unproject(point),
        getCanvas: () => this.canvas,
        moved: (moved) => {
          this.setClipVolume(moved);
          this.emit('clipvolume', moved);
        },
      },
      volume,
    );

    this.overlays.attach(handles, handles.element);

    return handles;
  }

  /** @internal `setTerrain`: its files (COGs, GeoPackages) read by the page's workers, its credits kept */
  protected sendTerrain(terrain: boolean | TerrainModel | TerrainOptions | undefined): void {
    const t = terrainSettings(terrain);
    const credits = this.engine.setTerrain(t?.options, [], t?.fileGrids ?? []);

    this.settings.terrain = t && { ...t, attributions: credits };
    this.credits.changed();
    this.requestRender();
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
    // A layer that works for another counted in that one's bytes
    const held = new Map<Layer, number>();

    this.layers.forEach((layer) => {
      const bytes = layer.id >= 0 ? byId.get(layer.id) : undefined;
      const shown = layer.worksFor ?? layer;

      if (bytes !== undefined) held.set(shown, (held.get(shown) ?? 0) + bytes);
    });

    const layers = this.listed.flatMap((layer) => {
      const bytes = held.get(layer);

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
        layers: this.listed,
        watch: (watcher) => this.frames.watch(watcher),
        gpuTiming: () => this.gpuTiming,
        setGpuTiming: (on) => this.setGpuTiming(on),
        gpuTimings: () => this.gpuTimings(),
        rasterStats: () => this.stats(),
        memory: () => this.memory(),
        reader: () => reportReader(assetUrl('isard_report_bg.wasm', undefined, this.assetsUrl)),
      },
      options.seconds,
    );
  }

  /** Times the parts of each frame on the GPU (`gpuTimings`): timestamps, read a few frames later, each part drawn in
   * a pass of its own meanwhile (slower); false where the device cannot (no `timestamp-query`) */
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

    const parts = Array.from({ length: (flat.length - 1) / 3 }, (_, k) => {
      const [code = 0, id = -1, ms = 0] = flat.subarray(1 + k * 3, 4 + k * 3);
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
  async pick(point: Point, options: PickOptions = {}): Promise<PickHit | undefined> {
    const asked = this.asked();
    const hit = await this.pickHit(point, options);
    const layer = hit && asked.get(hit.layer)?.layer;

    if (!layer) return hit;

    return layer.removed ? undefined : { ...hit, layer: layer.id };
  }

  /** What the engine answers a pick, its layer's id the one it had when asked */
  private async pickHit(point: Point, { radius = 0, layers }: PickOptions): Promise<PickHit | undefined> {
    const only = layers && Uint32Array.from(layersGiven('pick: layers', layers), (layer) => layer.id);

    return (await pickOnce(() => this.engine, point, radius, only))?.hit;
  }

  /**
   * The feature under a screen point (CSS pixels), or the nearest one within `radius` pixels: its layer handle, its
   * index there and, for line, circle and fill layers, the feature itself (an IFC model's element with its
   * properties, read from its file then: rejected when the worker keeping it failed); undefined if none. `layers` restricts the search to some layers (the others
   * hide nothing).
   */
  async pickFeature(point: Point, options: PickOptions = {}): Promise<FeatureHit | undefined> {
    const asked = this.asked();
    const hit = await this.pickHit(point, options);
    const found = hit && this.featureHit(hit, asked, point);

    // An IFC model's element: its properties read when it is picked, by the worker keeping its file
    if (found?.feature && found.layer instanceof ModelLayer && found.layer.getIfc()) {
      Object.assign(found.feature.properties, await this.engines.ifcProperties(found.layer.id, found.index));
    }

    return found;
  }

  /** The layers as a pick asked now finds them */
  private asked(): Asked {
    return new Map(this.layers.map((layer) => [layer.id, { layer, numbered: layer.numbering() }]));
  }

  /** A hit at `point` of a pick `asked` with these layers, with its layer handle and feature (a custom layer's: what its
   * `pick` answers there; none without a point, along a controller's ray); undefined if the layer is gone */
  private featureHit(hit: PickHit, asked: Asked, point?: Point): FeatureHit | undefined {
    const { layer, numbered } = asked.get(hit.layer) ?? {};

    if (!layer || layer.removed) return undefined;
    if (layer instanceof CustomLayer) {
      const object = point && layer.pickAt(point);

      return { layer, index: hit.index, feature: undefined, ...(object !== undefined && { object }) };
    }

    // Read from the layer only when it did not number its features as the pick was asked
    const read = !numbered && hasFeatures(layer) ? layer.featureAt(hit.index, hit.node) : undefined;
    const feature = numbered ? (numbered(hit.index) as Feature | undefined) : read;

    return { layer, index: hit.index, ...(hit.node !== undefined && { node: hit.node }), feature };
  }

  /** Coordinates in `crs` (metres of a projected CRS: easting, northing) under a screen point (CSS pixels), by default
   * in the map's own projection (`projection: 'EPSG:2154'`, `'EPSG:5490'`), else Web Mercator's (EPSG:3857); undefined
   * above the horizon */
  projected(point: Point, crs?: CrsLike): [x: number, y: number] | undefined {
    const lonLat = this.unproject(point);
    const code = planeCode(this.settings.projection);

    if (!lonLat) return undefined;

    const [x = Number.NaN, y = Number.NaN] = getCrs(crs ?? (code ? `EPSG:${code}` : 'EPSG:3857')).forward(lonLat);

    return [x, y];
  }

  /** Metres on the ground per CSS pixel at a screen point (default the center of the map), across the screen: for a
   * scale bar; undefined above the horizon */
  metersPerPixel(point?: Point): number | undefined {
    const [x, y] = point ?? [this.canvas.clientWidth / 2, this.canvas.clientHeight / 2];

    return this.engine.metersPerPixel(x, y);
  }

  /** The matrix (16 numbers, column-major, WebGL's clip space) of the local frame at a position and an altitude: metres,
   * x east, y north, z up; for the last frame drawn. An element of the page is placed in 3D with it (`Panel`) */
  localMatrix([lon, lat]: [lon: number, lat: number], altitude = 0): Float32Array {
    return this.engine.localMatrix(lon, lat, altitude);
  }

  /** The camera's gestures now (`Gestures`): each one on or off, their speeds */
  getGestures(): Filled<Gestures> {
    return this.interaction?.gestures ?? { ...DEFAULT_GESTURES, ...NO_GESTURES };
  }

  /** Turns gestures on or off, changes their speeds (`Gestures`): the ones given, the others kept
   * (`setGestures({ doubleClickZoom: false })` while a drawing takes double clicks) */
  setGestures(gestures: Gestures): void {
    this.interaction?.setGestures(gestures);
    // Reached with Tab while the keys move it
    labelCanvas(this.canvas, this.getGestures().keyboard, this.ariaLabel);
  }

  // ── Overlays and controls ──

  /** Adds a control in a corner of the map; controls stack from the corner inward. Nothing to do on a destroyed map
   * (one whose described controls were still loading) */
  addControl(control: Control, position: ControlPosition = 'top-right'): this {
    if (!this.gone) this.overlays.addControl(control, position);

    return this;
  }

  removeControl(control: Control): this {
    this.overlays.removeControl(control);

    return this;
  }

  /** Shows an element over the map that follows a position (as the markers of `isard/ui` do): `item.position` is called
   * now, then after every frame drawn */
  attachOverlay(item: Positioned, element: HTMLElement): void {
    this.overlays.attach(item, element);
  }

  /** Takes it off the map */
  detachOverlay(item: Positioned, element: HTMLElement): void {
    this.overlays.detach(item, element);
  }

  /** Places one overlay now (it moved), without drawing a frame */
  positionOverlay(item: Positioned): void {
    this.overlays.position(item);
  }

  // ── Layers ──

  /** Replaces the basemap and the IGN hillshade, under the other layers (hillshade by default: 0, none). The former
   * names of the Géoplateforme basemaps throw, naming the new ones */
  setBasemap(basemap: Basemap, hillshade = 0): void {
    checkBasemap(basemap);
    if (this.gone) return;
    this.basemaps.replace(basemap);
    // Off the Earth, the body's own color
    if (this.earth) {
      const sea = seaOf(basemap);

      this.settings.globeColor = sea;
      this.engine.setGlobeColor(...sea);
    }
    this.basemaps.addHillshade(hillshade);
    this.credits.changed();
  }

  /** @internal A layer's credits, shown by the attribution control while it is on the map */
  protected credit(layer: Layer, credit: string | undefined): void {
    if (credit) this.credits.set(layer, credit);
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

  /** @internal A layer made anew by `add`, in the place of `old` in the drawing order (old removed, unless `add`
   * throws); `before`: it was added under that layer, and stays there */
  rebuildLayer(old: Layer, add: () => Layer, before?: Layer): Layer {
    const index = this.layers.indexOf(old);
    // The first layer above that goes not with it: its companions are removed with it
    const above = index >= 0 ? this.layers.slice(index + 1).find((l) => !old.companions.includes(l)) : undefined;
    const layer = add();

    if (!before && index >= 0) layer.moveBefore(above);
    old.remove();

    return layer;
  }

  /** @internal A feature layer's file read off the page (`data/files.ts`), by a decoding worker */
  readFeatures(file: FeatureFileSource, kind: GeometryKind): Promise<FeatureFileRead> {
    this.checkAlive();

    return this.engines.readFeatures(file, kind);
  }

  /**
   * @internal Work the map waits on before it is idle (a vector style and its sprites downloaded, the vector tiles cut
   * in the workers, uploaded over frames): the engine knows only the tiles it holds, not those coming (an engine made
   * anew holds none until the workers cut them again from their cache, no request on the network meanwhile); a frame
   * once it is done, to tell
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

  /** Those waiting for the map to be idle (`whenIdle`), told too when it is destroyed or left blank (with why) */
  readonly #idleWaits = new Set<(failure?: Error) => void>();

  /** Why the map draws nothing more: the GPU lost and no new device given; undefined while it can draw */
  #leftBlank: Error | undefined;

  /** @internal Resolves once the map is idle (everything in view loaded and drawn), or destroyed: nothing more to wait
   * for. Rejects when the GPU was lost and no new device given: nothing will be drawn */
  whenIdle(): Promise<void> {
    if (this.gone) return Promise.resolve();
    if (this.#leftBlank) return Promise.reject(this.#leftBlank);

    return new Promise((resolve, reject) => {
      const done = (failure?: Error) => {
        off();
        this.#idleWaits.delete(done);
        if (failure) reject(failure);
        else resolve();
      };
      const off = this.on('idle', () => done());

      this.#idleWaits.add(done);
      this.frames.requestIdle();
    });
  }

  /** @internal The glyphs of the symbol layers, loaded on first use */
  get glyphs(): Glyphs {
    this.#glyphs ??= new Glyphs(() => this.#engine, this.glyphsUrl);

    return this.#glyphs;
  }

  /** @internal The icons of the symbol layers: the application's images and the vector basemaps' sprites */
  get icons(): Icons {
    this.#icons ??= new Icons(() => this.#engine);

    return this.#icons;
  }

  /**
   * An image for the symbol layers' icons (`icon: name`), as MapLibre's `addImage`: its pixels (an image, a canvas,
   * `ImageData`, or RGBA bytes with their size), `pixelRatio` 2 for an image drawn at twice its CSS size; `sdf` for a
   * signed distance field drawn in the `iconColor`; `stretchX`, `stretchY` and `content` for an icon stretched around its
   * text. An image of the same name is replaced, and the labels whose icons name it are made again: not made to be
   * redrawn at each frame
   */
  addImage(
    name: string,
    image: Pixels | (CanvasImageSource & { width: number; height: number }),
    options: ImageOptions = {},
  ): void {
    const pixels = 'data' in image ? image : readPixels(image);

    if (!pixels) throw new Error(`isard: the image ${name} has no pixels`);
    this.icons.add(name, pixels, options);
    this.imageChanged(name);
  }

  /** The image `name` added, replaced or removed: the symbol layers whose icons name it labelled again */
  private imageChanged(name: string): void {
    this.layers.forEach((layer) => {
      if (layer instanceof SymbolLayer) layer.imageChanged(name);
    });
  }

  hasImage(name: string): boolean {
    return this.#icons?.has(name) ?? false;
  }

  removeImage(name: string): void {
    this.#icons?.remove(name);
    this.imageChanged(name);
  }

  /**
   * Vector tiles with a MapLibre style (OpenFreeMap's Positron by default): `tiles.vectors(…)` draws its fills, lines and
   * buildings (or a subset), `tiles.labels(…)` its labels.
   * `setBasemap('osm-positron')` draws the basemap with a vector layer and the labels.
   */
  vectorTiles(options: VectorTilesOptions = {}): VectorTiles {
    const tiles = new VectorTiles(this, options);

    // Its workers stop with the map
    this.vectorSets.add(tiles);

    return tiles;
  }

  /** @internal Places a layer another object of the map made (`VectorTiles.vectors`), under `before` if given, with its
   * credits */
  placeLayer<L extends Layer>(layer: L, before?: Layer, credit?: string): L {
    const placed = this.place(layer, before);

    this.credit(placed, credit);

    return placed;
  }

  /** @internal Forgets a destroyed `VectorTiles` */
  dropVectorTiles(tiles: VectorTiles): void {
    this.vectorSets.delete(tiles);
  }

  /**
   * @internal The pool the tasks of a `VectorTiles` run on: the map's (shared by its `VectorTiles`, a source tile kept
   * once for all of them), or a pool of its own (`own`, to stop with it) when it asks for another count of workers
   */
  vectorTasks(workers?: number): { pool: TaskPool; own: boolean } {
    return this.engines.tileTasks(workers);
  }

  /** @internal The map itself (`GeoMapApi`'s methods give it to the layers they make, first in their constructor) */
  protected get host(): GeoMap {
    return this;
  }

  /** @internal */
  protected place<L extends Layer>(layer: L, before: Layer | undefined): L {
    this.checkAlive();
    this.checkBefore(before);
    this.addLayer(layer);
    if (before) this.moveLayer(layer, before);

    return layer;
  }

  /** @internal A WFS followed into a layer (`followWfs`), given again to a new engine, stopped with the layer */
  protected startFollow<P = Properties>(layer: FollowedLayer<P>, options: FollowWfsOptions): FollowedWfs {
    this.checkAlive();

    const host = {
      onViewChange: (listener: () => void) => {
        const offs = [this.on('moveend', listener), this.on('resize', listener), this.on('idle', listener)];

        return () => {
          offs.forEach((off) => {
            off();
          });
        };
      },
      forget: (item: InScene) => this.inScene.delete(item),
      failed: (error: unknown, what?: FailedSource, say?: SayFailure) => this.failed(error, what, say),
    };
    const followed = new WfsFollow<P>(host, layer, options);

    this.inScene.add(followed);
    followed.attach(this.engine);
    layer.whenRemoved.push(() => followed.stop());

    return followed;
  }

  /**
   * The page's own drawing at its place among the layers, in every frame (see `CustomLayerInterface`): WebGPU with the
   * map's device (`render`), or the page's own WebGL in a canvas the map copies (`renderCanvas`), with the matrices
   * of the frame (`frame.matrixAt`); under `before` if given. A three.js scene: `isard/three`
   */
  addCustomLayer(layer: CustomLayerInterface, options: CustomLayerOptions = {}): CustomLayer {
    const custom = new CustomLayer(
      this,
      layer,
      this,
      (lon, lat, altitude) => this.engines.customMatrix(lon, lat, altitude),
      options.visible ?? true,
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

  /** @internal See `LayerHost.beforeNextFrame` */
  beforeNextFrame(run: () => void): void {
    if (this.#immersive) run();
    else this.frames.beforeNext(run);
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

  /** The canvas's pixels and the engine's viewport, at the pixel ratio of the quality drawn; its size (CSS pixels) */
  private sizeCanvas(): { width: number; height: number } {
    const { clientWidth: width, clientHeight: height } = this.canvas;
    const ratio = Math.min(window.devicePixelRatio || 1, this.quality.pixelRatio);

    // A container not shown yet has no size, and the GPU refuses a canvas of none: one CSS pixel, as `Engine.resize`,
    // and one pixel at least, as the engine's frame (a page zoomed out has a ratio under 0.5)
    const pixels = (size: number) => Math.max(1, Math.round(Math.max(1, size) * ratio));

    this.canvas.width = pixels(width);
    this.canvas.height = pixels(height);
    this.engine.resize(width, height, ratio);

    return { width, height };
  }

  private resize(): void {
    if (this.#lost) return;

    const { width, height } = this.sizeCanvas();

    this.overlays.size = [width, height];
    this.emit('resize', { width, height });
    // Destroyed by a listener
    if (this.gone) return;
    // Draw at once: a resized canvas is cleared, waiting one frame would flash
    this.frames.drawNow();
  }

  /**
   * Frees the map: its engine, its workers, its layers, what it put in the page. Calls that come later do nothing (its
   * getters answer what they last did, its layers' methods draw nothing), but those that would add a layer, an effect or
   * vector tiles, which throw `isard: the map was destroyed`: a `load` whose file arrives then rejects with it
   */
  destroy(): void {
    [...this.inScene].forEach((item) => {
      item.remove();
    });
    if (this.gone) return;
    this.gone = true;
    this.failures.stop();
    this.endXR();
    this.stopSharpening();

    const camera = this.getCamera();

    this.frames.stop();
    this.clock.stop();
    this.hoverPick.cancel();
    this.basemaps.destroy();
    [...this.vectorSets].forEach((tiles) => {
      tiles.remove();
    });
    this.vectorSets.clear();
    this.unwatchRatio();
    this.unwatchRules();
    this.resizeObserver.disconnect();
    this.interaction?.destroy();
    this.engines.destroy();
    // What the layers started stops (a video, a download, a listener), and the custom layers free their GPU objects,
    // while the device is there: it goes with the engine
    this.#layers.forEach((_, layer) => {
      layer.end();
    });

    // A listener that destroys the map is called from a frame, a resize, a change of the time: what follows it there
    // finds a map that answers and does nothing
    const { model } = this;

    this.model = destroyedModel(model);
    model.free();
    this.engine.free();
    // Work still under way (labels being shaped, tiles arriving, timers) may call the engine after this: it finds one
    // that does nothing, and nothing is drawn again
    this.#engine = destroyedEngine(camera);
    this.#lost = true;
    this.overlays.destroy();
    this.#idleWaits.forEach((done) => {
      done();
    });
    this.listeners.clear();
  }
}
