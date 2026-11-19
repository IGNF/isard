/** Public types of the `isard` package */

import type { TileGrid } from './cartography/grid.ts';
import type { RasterLayer } from './cartography/raster.ts';
import type { VectorTiles } from './cartography/vectortiles.ts';
import type { Feature, FeatureData, Geometry, Ramp, Size } from './data/features.ts';
import type { DecoderUrls } from './decoding/decoders.ts';
import type { CrsLike } from './geodesy/crs.ts';
import type { Layer } from './layers/layers.ts';
import type { Clock } from './map/clock.ts';
import type { DescribedLayer } from './map/layer-spec.ts';
import type { QualitySettings } from './map/quality.ts';
import type { PngEncoding } from './relief/terrain.ts';
import type { Json } from './style/vectorstyle.ts';
import type { ControlSpec } from './ui/control-spec.ts';
import type { AttributionOptions } from './ui/controls.ts';
import type {
  Camera,
  Engine,
  NetworkStats,
  PointCloudStats,
  RasterLayerStats,
  Tiles3dStats,
} from './wasm/isard_webgpu.js';

export type LonLat = [lon: number, lat: number];
export type Point = [x: number, y: number];

/**
 * The named basemaps. OpenFreeMap's vector styles, OpenStreetMap data worldwide, their labels above the other layers:
 * `osm-positron` (light grey, quiet: data over it reads first), `osm-liberty` and `osm-bright` (in colour), `osm-dark`
 * (near black: bright data over it, a wind's particles, lights). The
 * Géoplateforme's (IGN, France): rasters (`ign-plan`, `ign-plan-grey`, `ign-ortho`, the aerial photographs) or vector
 * tiles with their labels (`ign-plan-vector`, `ign-plan-grey-vector`, the PLAN.IGN styles).
 */
export type BasemapName =
  | 'osm-positron'
  | 'osm-liberty'
  | 'osm-bright'
  | 'osm-dark'
  | 'ign-plan'
  | 'ign-plan-grey'
  | 'ign-ortho'
  | 'ign-plan-vector'
  | 'ign-plan-grey-vector'
  | 'none';

/** A basemap by name (see `BasemapName`) */
export type Basemap = BasemapName;

/**
 * The Earth's named terrain models. `'terrain-tiles'`: worldwide, the Terrain Tiles of AWS's open data registry
 * (SRTM, EU-DEM, GMTED… merged by Mapzen, 30 m in most places), the sea floor flattened at sea level. `'ign'`: France,
 * the IGN's RGE ALTI from the Géoplateforme (1 to 5 m), raised by the French geoid to heights above the ellipsoid.
 */
export type TerrainModel = 'terrain-tiles' | 'ign';

/** How tiles encode their altitudes: `'float32'`, raw little-endian floats (`image/x-bil;bits=32`, an ArcGIS raw
 * grid); `'terrarium'`, the colors of a PNG, `R × 256 + G + B / 256 - 32768`; `'mapbox'`, those of Terrain-RGB,
 * `(R × 65536 + G × 256 + B) / 10 - 10000` */
export type TerrainEncoding = 'float32' | 'terrarium' | 'mapbox';

/** A file of altitudes read whole or by ranges rather than as tiles: a Cloud-Optimized GeoTIFF, a DTED cell */
export type TerrainFormat = 'cog' | 'dted';

/** How a source of a composed relief (`TerrainOptions.sources`) lays its altitudes over those before it: `'replace'`
 * them, or `'add'` or `'subtract'` its values (a height, a depth) */
export type TerrainMode = 'replace' | 'add' | 'subtract';

/** A source of a composed relief: a model, the altitudes of a `url`, or a constant `height`; where it applies
 * (`bounds`, `mask`) and how (`mode`) */
export interface TerrainSource {
  /** One of the Earth's named models (default `'terrain-tiles'` on the Earth, without `url` or `height`) */
  model?: TerrainModel;
  /** Altitudes of 256 × 256 tiles, as `TerrainOptions.url` */
  url?: string;
  /** The CRS of a COG `url` whose CRS is not built in */
  crs?: CrsLike;
  /** How the tiles of `url` encode their altitudes (default `'float32'`) */
  encoding?: TerrainEncoding;
  /** What `url` is when its extension does not say (a `blob:` URL of a file dropped on the page) */
  format?: TerrainFormat;
  /** Credits of its altitudes (HTML), shown while the relief is on the map (default its model's) */
  attribution?: string;
  /** A constant in metres instead of a model: an altitude (a platform, a pit's floor), or with `'add'` and
   * `'subtract'` a height or a depth */
  height?: number;
  /** Finest level of its tiles; finer, its tiles of this level are interpolated (default the model's, else 15) */
  maxZoom?: number;
  /** Where it applies: west, south, east, north in degrees (default everywhere) */
  bounds?: [west: number, south: number, east: number, north: number];
  /** Where it applies: within a polygon (its holes left out) */
  mask?: Extract<Geometry, { type: 'Polygon' | 'MultiPolygon' }>;
  /** (default `'replace'`) */
  mode?: TerrainMode;
}

/**
 * How tiles load and show. 'immediate' (default): everything visible loads, tiles show as soon as they arrive.
 * 'smooth': during flights the levels flown through are skipped, off-center tiles wait while the camera moves, tiles
 * fade in (a 3D Tiles tile and the one it replaces cross-faded, dithered); fewer downloads, for slow networks or GPUs. The 3D Tiles skip the levels flown through in either mode: during
 * a flight (`flyTo`, `easeTo`) only the tiles nothing covers yet and the destination's load.
 */
export type LoadingMode = 'immediate' | 'smooth';

/** A conic conformal projection of France the map can be drawn flat in: Lambert-93, the CC zones */
export type ConicProjection =
  | 'EPSG:2154'
  | 'EPSG:3942'
  | 'EPSG:3943'
  | 'EPSG:3944'
  | 'EPSG:3945'
  | 'EPSG:3946'
  | 'EPSG:3947'
  | 'EPSG:3948'
  | 'EPSG:3949'
  | 'EPSG:3950';

/** A transverse Mercator projection the map can be drawn flat in: the UTM zones of WGS 84 (EPSG:32601 to 32660 north,
 * 32701 to 32760 south) and of ETRS89 (25828 to 25838), the French overseas territories' grids: the Antilles (RGAF09,
 * EPSG:5490), French Guiana (RGFG95, 2972), Réunion (RGR92, 2975), Mayotte (RGM04, 4471), Saint Pierre and Miquelon
 * (RGSPM06, 4467) */
export type TransverseProjection =
  | 'EPSG:5490'
  | 'EPSG:2972'
  | 'EPSG:2975'
  | 'EPSG:4471'
  | 'EPSG:4467'
  | `EPSG:326${number}`
  | `EPSG:327${number}`
  | `EPSG:258${number}`;

/** A polar stereographic projection the map can be drawn flat in: NSIDC's north (EPSG:3413), the Arctic's (3995), the
 * Antarctic's (3031), the Universal Polar Stereographic's (32661 north, 32761 south). The data stays Web Mercator's: it
 * reaches 85.05° of latitude, the poles beyond left blank */
export type PolarProjection = 'EPSG:3413' | 'EPSG:3995' | 'EPSG:3031' | 'EPSG:32661' | 'EPSG:32761';

/** 'globe': a sphere at low zoom, blending into Web Mercator between zooms 5 and 7, up to three levels later under a
 * tilted camera (it sees much farther than its center: the horizon stays curved). A `ConicProjection`
 * (`'EPSG:2154'`, Lambert-93), a `TransverseProjection` (`'EPSG:5490'`, the Antilles' UTM 20 N) or a `PolarProjection`
 * (`'EPSG:3413'`, the Arctic): a flat view in it,
 * as iTowns' `PlanarView`, its north the grid's, a zoom level the metres per pixel of Web Mercator's at the
 * projection's latitude of origin (46.5° for Lambert-93, the equator for a UTM zone, a polar grid's standard parallel)
 * wherever the view goes; the data
 * placed in it point by point */
export type Projection = 'globe' | 'mercator' | ConicProjection | TransverseProjection | PolarProjection;

/** A body to draw the map on, other than the named ones (`CelestialBody`) */
export interface BodyOptions {
  /** Equatorial radius, metres */
  radius: number;
  /** Flattening of its ellipsoid, 0 for a sphere (default 0) */
  flattening?: number;
  /** An atmosphere: its halo around the globe, true for the Earth's light blue, or a CSS color (its alpha the
   * halo's strength) (default false) */
  atmosphere?: boolean | string;
  /** Color of the globe where no tile covers it (past the Web Mercator latitudes, 85°), a CSS color (default
   * `#808080`) */
  color?: string;
  /** Lowest and highest altitudes of its ground, metres around the ellipsoid: what its relief may raise into view
   * (default ±1 % of the radius) */
  relief?: [lowest: number, highest: number];
}

/**
 * The body the map is drawn on: 'earth' (WGS 84, the default), 'moon' (a sphere of 1 737 400 m, no atmosphere),
 * 'mars' (a sphere of 3 396 190 m, its equatorial radius, a thin dusty halo; planetocentric latitudes) or another
 * one. Zoom levels keep their meaning on screen (the Web Mercator tile pyramid), their metres follow the body:
 * altitudes, relief, buildings, 3D Tiles. Off the Earth, the map has none of the Earth's defaults: no basemap, no
 * credits, and space for its background; the Moon and Mars have NASA's relief for `terrain: true`.
 */
export type CelestialBody = 'earth' | 'moon' | 'mars' | BodyOptions;

/** What the camera does not go through (`GeoMapOptions.collisions`) */
export interface Collisions {
  /** The eye kept above the relief (default true): tilted towards a hill or zoomed in close on a slope, the camera
   * tilts up, the point it looks at kept, rather than go under it (as Cesium and Google Earth do). Without relief, the
   * plane at sea level is never crossed anyway */
  ground?: boolean;
  /** The eye kept before the buildings (default false): 3D Tiles, extrusions, models, whatever stands between it and
   * the point it looks at, measured along that line after each frame (a frame or two late). An eye among them (under
   * the roofs round it, or just over them) comes in along its line to stand before the wall, its pitch and bearing
   * kept, as a game's camera following a character: following a vehicle down a street (`follow`), it stays in the
   * street rather than over the roofs. An eye high over them stays, whatever hides the point it looks at. A camera the application sets
   * keeps its zoom (`getCamera`), the next frames drawn from it again; a street-level view is left alone */
  buildings?: boolean;
  /** The eye's least height above the relief and the buildings, metres (default 2); never less than its near plane's
   * distance, which would cut them */
  clearance?: number;
}

/** A level of the map's quality (`GeoMapOptions.quality`) */
export type Quality = 'high' | 'medium' | 'low';

export interface GeoMapOptions extends Partial<Camera> {
  /** The body the map is drawn on (default 'earth'); set at creation */
  body?: CelestialBody;
  /** Default 'globe' */
  projection?: Projection;
  /** Default 'immediate' */
  loading?: LoadingMode;
  /** The basemap (default 'osm-positron'; 'none' off the Earth) */
  basemap?: Basemap;
  /** Opacity of the IGN hillshade over the basemap (France, Géoplateforme), 0 for none (default 0) */
  hillshade?: number;
  /** Color behind the map (sky of tilted flat views), a CSS color (default `#f2f2f0`; black off the Earth) */
  background?: string;
  /** Space behind the globe: stars and atmosphere halo, fading out as the globe turns flat (default true) */
  sky?: boolean;
  /** The time of the map's clock (`setTime`), what the layers that follow it show (default now) */
  time?: Date | number;
  /** The sun casting the shadows of buildings, trees, models and the relief (`setSun`); none by default */
  sun?: SunOptions;
  /** What the map draws less of on a device that cannot keep up (`setQuality`): `'high'` (the default) all of it;
   * `'medium'` at most 1.5 device pixels a CSS pixel, the 3D Tiles coarser far away; `'low'` one device pixel a CSS
   * pixel, no sun's shadows, the 3D Tiles coarser still; `'auto'` high, a level lower each time the frames stay slow
   * while the map moves (`'quality'` event) */
  quality?: Quality | 'auto';
  /** The frames a second the map draws at most, as Cesium's (`setTargetFrameRate`); none by default: the display's rate. A map that keeps
   * moving (models along their paths, a flow, the clock playing) at 30 does half the GPU's work of 60, for a laptop on
   * battery or a phone that heats; the clock, flows and models' clips step in the frames drawn only. Drawn on the
   * display's refreshes that fall on its beat: on a 60 Hz display, 45 draws every other refresh at times */
  targetFrameRate?: number;
  /** The GPU memory, megabytes, the layers' tiles (3D Tiles, point clouds, vector tiles) and the rasters' tiles may
   * hold all together: past it the tiles drawn least recently are unloaded, whichever their layer, the vector tiles
   * (those of the view) kept (`GeoMap.memory`). `'auto'` (the default): 256 on a touch screen (a phone, a tablet: iOS
   * closes a page past about a gigabyte, the page's workers included), 1024 elsewhere. Set at creation */
  memory?: number | 'auto';
  /** The memory, megabytes, the 3D Tiles layers' tiles kept on the CPU as their workers decoded them may hold all
   * together: a tile unloaded from the GPU (past `memory`) and seen again is uploaded from there, neither downloaded
   * nor decoded again; past it the tiles drawn least recently are given back. `'auto'` (the default): 64 on a touch
   * screen (its CPU's memory is its GPU's), 256 elsewhere; 0 keeps none. Set at creation */
  tilesCache?: number | 'auto';
  /** Multisampled antialiasing of the canvas (default true): the edges of the buildings, 3D Tiles and models smooth.
   * False draws each pixel once (lines and halos antialias themselves): wide translucent layers, a network's halo over
   * a region, cost up to four times less on an integrated GPU (MapLibre's default). Set at creation */
  antialias?: boolean;
  /** The engine on wgpu (#146): 'auto' (default) WebGPU where the browser gives an adapter, else wgpu's WebGL2 fallback;
   * 'webgpu' or 'webgl' forces one */
  renderer?: 'auto' | 'webgpu' | 'webgl2';
  /** Relief under the basemap: true for the body's terrain model (on the Earth the worldwide Terrain Tiles; NASA's on
   * the Moon and Mars: LOLA, MOLA), one of the Earth's models by name (`'ign'`: France, RGE ALTI), or its options
   * (default false; on another body, its `url` is required). Network layers are draped on it */
  terrain?: boolean | TerrainModel | TerrainOptions;
  minZoom?: number;
  maxZoom?: number;
  /** Highest pitch, degrees, up to 85 (default 70) */
  maxPitch?: number;
  /** What the camera does not go through (`Collisions`; default the relief, 2 m above it); `setCollisions` changes
   * it */
  collisions?: Collisions;
  /** Seen through parallel rays (an orthographic projection): a top view or a section without vanishing lines, at the
   * scale the perspective has at the center (default false); on the plane only, the globe in perspective */
  orthographic?: boolean;
  /** Sky over the plane, seen when the camera is tilted towards the horizon, and the fog the ground fades into
   * (MapLibre's `setSky`); default none: the background color */
  atmosphere?: AtmosphereOptions;
  /** Mouse, touch and keyboard controls (default true): false for none, whatever `gestures` says */
  interactive?: boolean;
  /** Which gestures move the camera and how fast (`Gestures`; default all, at their speeds); `setGestures` changes
   * them */
  gestures?: Gestures;
  /** Accessible name of the map, read by screen readers (default 'Map') */
  ariaLabel?: string;
  /** A preset of map options (`IGN_PRESETS`: `'ign'`, `'ign-3d'`, `'ign-ortho-3d'`), the other options over it */
  preset?: 'ign' | 'ign-3d' | 'ign-ortho-3d';
  /** The folder isard's files are served from (its engines, `isard_webgpu_bg.wasm`, `isard_webgl2_bg.wasm`, its
   * modules, `isard_points_bg.wasm`, `isard_potree_bg.wasm`, `isard_tiles3d_bg.wasm`, `isard_sog_bg.wasm`, `isard_tess_bg.wasm`,
   * `isard_grid_bg.wasm`, and its
   * workers, `decoder.worker.js`, `basemap.worker.js`): one option for a bundler that moves them, the `…Url` options
   * below for each one. `isard/vite` sets it for the whole page; default next to the module */
  assetsUrl?: string | URL;
  /** Where to load the engine on WebGPU from (`isard_webgpu_bg.wasm`), when a bundler does not resolve the default URL */
  webgpuWasmUrl?: string | URL;
  /** Where to load the engine's WebGL2 fallback from (`isard_webgl2_bg.wasm`, for a browser without WebGPU), when a
   * bundler does not resolve the default URL */
  webgl2WasmUrl?: string | URL;
  /** Where the decoding workers load the point cloud module from (`isard_points_bg.wasm`, the LAZ decoder of COPC),
   * when a bundler does not resolve the default URL. Loaded with the first point cloud only */
  pointsWasmUrl?: string | URL;
  /** Where the decoding workers load the 3D Tiles module from (`isard_tiles3d_bg.wasm`: a tile's content decoded for
   * the GPU), when a bundler does not resolve the default URL. Loaded with the first tile */
  tiles3dWasmUrl?: string | URL;
  /** Where the basemap workers load the tessellation module from (`isard_tess_bg.wasm`: the vector tiles drawn as
   * geometry, `vectorTiles().vectors()`, made ready for the GPU off the main thread), when a bundler does not resolve
   * the default URL. Loaded with the first tile of geometry; without it, the main thread does that work */
  tessWasmUrl?: string | URL;
  /** Where the workers load the grid module from (`isard_grid_bg.wasm`: GRIB2 and NetCDF files read by
   * `map.readGrids`), when a bundler does not resolve the default URL. Loaded with the first file */
  gridWasmUrl?: string | URL;
  /** Where to load the vector basemap worker from, when a bundler does not resolve the default URL */
  basemapWorkerUrl?: string | URL;
  /** Texture size of the vector basemap's tiles, pixels (default 512: lines and edges sharp at every zoom on a screen
   * of pixel ratio 1). 256: a quarter of the drawing in the workers, of the uploads and of the GPU memory, for lines
   * and edges a little softer between two zoom levels (the tiles are shown 181 to 362 CSS pixels wide) */
  basemapTileSize?: number;
  /** Glyphs of the symbol layers: a URL with `{fontstack}` and `{range}` (MapLibre's glyph format; default
   * OpenFreeMap's fonts, Noto Sans). A vector basemap's labels take the glyphs of its style */
  glyphs?: string;
  /** Workers decoding 3D Tiles off the main thread: a count, or false to decode on the main thread (default: cores - 1,
   * 1 to 4). False (or 0) also decodes the PNG relief and reprojects the equirectangular rasters on the main thread,
   * else done by the vector basemap's workers */
  workers?: number | false;
  /** Where to load the decoding worker from, when a bundler does not resolve the default URL */
  workerUrl?: string | URL;
  /** Folders of the Draco and Basis Universal decoders, loaded by the workers on first use (default: the official
   * builds on gstatic.com and jsDelivr; self-host them for offline or locked-down networks). They run through
   * `new Function`: a Content Security Policy needs `'unsafe-eval'` (see `DecoderUrls`) */
  decoders?: Partial<DecoderUrls>;
  /** Credits at the bottom right: false for none, or its options (default true: the credits of the basemap,
   * hillshade and relief in use, compact on maps narrower than 640 px) */
  attributionControl?: boolean | AttributionOptions;
  /** The layers added once the map is made, in this order, each by its type and the options of its `add…` method as
   * `map.load` takes it (`{ type: 'raster', url }`, `{ type: 'lines', data, color }`, `{ type: 'pmtiles', url }`…):
   * the map's description in one object. A feature layer's `data` may be the URL of a GeoJSON file, downloaded first.
   * `create` resolves with them added; each layer's `ready`, once it is drawn. An `id` keeps a layer across
   * `map.setSpec` */
  layers?: readonly DescribedLayer[];
  /** The controls put in the map's corners once it is made, each by its type and the options of its class:
   * `{ type: 'navigation', position: 'top-right', visualizePitch: true }`, `'scale'`, `'search'`, `'coordinates'`,
   * `'minimap'`, `'time'`, `'attribution'` (one listed takes the place of `attributionControl`'s) */
  controls?: readonly ControlSpec[];
}

export interface TerrainOptions {
  /** One of the Earth's named models (default `'terrain-tiles'` on the Earth); unused with a `url` */
  model?: TerrainModel;
  /** Altitudes of 256 × 256 tiles in `encoding`: a WMS GetMap URL with {bbox} (EPSG:3857 on the Earth, the body's
   * Mercator metres elsewhere: the sphere of its radius), a tile URL with {z}, {x} and {y}, or an ArcGIS image service
   * (a URL ending in `/ImageServer`), asked for raw altitudes in the body's Mercator, or a Cloud-Optimized GeoTIFF
   * (`.tif`, `.tiff`: its first sample, metres, read by range requests in any CRS), or a DTED cell (`.dt0`, `.dt1`,
   * `.dt2`: levels 0 to 2, read whole; one degree, `sources` for several) (default: the `model`'s; on the Moon and
   * Mars, NASA's Trek LOLA and MOLA models) */
  url?: string;
  /** What `url` is when its extension does not say (a `blob:` URL of a file dropped on the page) */
  format?: TerrainFormat;
  /** Credits of its altitudes (HTML), shown while the relief is on the map (default its model's) */
  attribution?: string;
  /** The CRS of a COG `url` whose CRS is not built in (`proj4('EPSG:2056')`, or a name registered) */
  crs?: CrsLike;
  /** How the tiles of `url` encode their altitudes (default `'float32'`); `'terrarium'` and `'mapbox'` take a URL with
   * {z}, {x} and {y} */
  encoding?: TerrainEncoding;
  /** Vertical exaggeration, 1 for the true relief (default 1) */
  exaggeration?: number;
  /** Several sources composed in order, each laid over those before it where it has altitudes, within its bounds and
   * mask: a finer model over an area, a bathymetry under the land, a pit dug, a project's earthworks. The layers on the
   * relief and `elevationAt` follow the composed surface. With sources, `model`, `url`, `crs` and `encoding` are
   * unused */
  sources?: TerrainSource[];
  /** Finest level of the relief, up to 15 (default 15; 14 for the Terrain Tiles, 8 for the Moon's and Mars's models). It
   * starts at level 6 on the Earth, coarser on bodies of a larger relief for their size (3 on the Moon and Mars) */
  maxZoom?: number;
  /** Altitudes over France, mainland and overseas, raised by the height of the IGN's geoid (0 away from France), to
   * heights above the ellipsoid (those of 3D Tiles); false keeps the altitudes as served (NGF-IGN69 for the IGN's)
   * (default true for the `'ign'` model, or `sources` with it; false otherwise) */
  geoid?: boolean;
}

/** Sky, horizon and fog over the plane, with the names and meanings of MapLibre's `setSky` */
export interface AtmosphereOptions {
  /** A CSS color (default `#9cc7ec`) */
  skyColor?: string;
  /** (default `#e8f1f8`) */
  horizonColor?: string;
  /** (default `#f2f5f8`) */
  fogColor?: string;
  /** Blend from the horizon to the sky color, share of the field of view above the horizon, 0-1 (default 0.6) */
  skyHorizonBlend?: number;
  /** Blend from the horizon to the fog color below the horizon, 0-1 (default 0.7) */
  horizonFogBlend?: number;
  /** Share of the distance to the far plane over which the ground fades into the fog, 0-1 (default 0.4) */
  fogGroundBlend?: number;
}

/** The sun casting shadows (`GeoMap.setSun`): where it stands, by date or by hand, and how dark its shadows are */
export interface SunOptions {
  /** The time: the sun where it stands then over the map's center (default now, unless `azimuth` and `altitude`) */
  date?: Date;
  /** The sun at the map's time (`setTime`), following it as it runs (`play`), rather than at `date` */
  clock?: boolean;
  /** Degrees clockwise from north, with `altitude`: the sun placed by hand */
  azimuth?: number;
  /** Degrees above the horizon; at or under it, no shadows */
  altitude?: number;
  /** How dark the shadows are, 0 to 1 (default 0.35) */
  opacity?: number;
  /** How dark the night is, 0 to 1: the scene tinted in its blue, the windows of the buildings and the streets of
   * `vectors()` lit, the labels light on dark. By default from the sun's altitude: falling from 6° above the horizon
   * to 6° under it */
  night?: number;
}

/** What can be seen from a point (`GeoMap.setViewshed`); with several observers, the colors, the opacity, the cone's
 * color and the altitude are the first one's */
export interface ViewshedOptions {
  /** The observer */
  position: LonLat;
  /** Metres above the ground (default 1.7, eye level) */
  height?: number;
  /** Metres around the observer that are tinted (default 1000) */
  range?: number;
  /** A CSS color for what is seen (default `#2f9e44`) */
  visibleColor?: string;
  /** A CSS color for what is hidden (default `#e03131`) */
  hiddenColor?: string;
  /** How strongly the colors tint the scene, multiplied into it so that its textures and shading stay, 0-1 (default
   * 0.7) */
  opacity?: number;
  /** A CSS color for the cone drawn in 3D (one way only): its fan through the axis, at the eye's height and tilted
   * with it, from the eye to the range; solid where nothing hides it, faint behind the scene; none by default */
  coneColor?: string;
  /** To look one way only (a camera, a lookout), degrees clockwise from north; all around without it */
  direction?: number;
  /** Degrees above the horizon the cone looks, negative below (default 0) */
  tilt?: number;
  /** Angle of view across, degrees (default 60) */
  fov?: number;
  /** Angle of view up and down, degrees (default 40) */
  verticalFov?: number;
  /** A coverage at this altitude (metres above sea level) in place of the scene's tint: the plane at that altitude
   * (the shell round the globe) tinted where an observer sees it and where one reaches it hidden by the relief, the
   * buildings or the 3D Tiles (a radar's coverage of an aircraft flying there; the elevation limits by `tilt` and
   * `verticalFov`, the azimuth's by `direction` and `fov`), left out under the relief */
  altitude?: number;
  /** The space within reach drawn in 3D as a haze, up to the scene (default false): what an observer sees of it in
   * `visibleColor`, what the relief, the buildings or the 3D Tiles hide in `hiddenColor`, fainter, the surfaces
   * tinted as without it (a radar's coverage volume; the limits in elevation by `tilt` and `verticalFov`, in azimuth
   * by `direction` and `fov`) */
  volume?: boolean;
}

/** What every clipping volume has (`ClipVolume`) */
interface ClipVolumeBase {
  /** Metres of its foot above the ground (or above the ellipsoid, `altitudeReference: 'sea'`); 0 by default */
  altitude?: number;
  /** What the altitude is above: `'ground'` (the relief, the default) or `'sea'` (the ellipsoid), as the models' */
  altitudeReference?: 'ground' | 'sea';
  /** Metres up from its foot */
  height: number;
  /** What is cut: `'inside'` (the default) what lies inside the volume, `'outside'` what lies outside it */
  cut?: 'inside' | 'outside';
  /** A CSS color for the faces the cut opens, the inside of walls and floors (default `#d9cfc1`); `null` leaves them
   * open */
  sectionColor?: string | null;
  /** Handles on the volume to size and move it with the pointer: a disc on each of a box's faces, on a cylinder's rim,
   * on each of a polygon's vertices, on the top and the bottom, and one at its middle to move it; the map tells each
   * change by `'clipvolume'`. None by default */
  handles?: boolean;
}

/** A box: its foot's center, its size, its heading */
export interface ClipBox extends ClipVolumeBase {
  shape: 'box';
  /** The center of its foot */
  position: LonLat;
  /** Metres across its heading */
  width: number;
  /** Metres along its heading */
  length: number;
  /** Degrees clockwise from north of its length; 0 by default */
  heading?: number;
}

/** A cylinder standing up: its foot's center, its radius */
export interface ClipCylinder extends ClipVolumeBase {
  shape: 'cylinder';
  /** The center of its foot */
  position: LonLat;
  /** Metres */
  radius: number;
}

/** A prism standing on a polygon: a building's outline, a plot */
export interface ClipPolygon extends ClipVolumeBase {
  shape: 'polygon';
  /** Its vertices, 3 to 16, open (its last not repeating its first) */
  polygon: LonLat[];
}

/**
 * A volume cutting the map's 3D layers (`GeoMap.setClipVolume`): a box, a cylinder or a prism on a polygon. The models,
 * the 3D Tiles, the extrusions and the point clouds are cut; the ground and the flat layers stay whole. What lies
 * inside it is cut, all around it stays (a cutaway, to look into a building or under the ground), or what lies outside
 * it (a BIM viewer's section box); the faces the cut opens filled, as a section on a plan.
 */
export type ClipVolume = ClipBox | ClipCylinder | ClipPolygon;

/** An eye at street level (`GeoMap.setFirstPerson`) */
export interface FirstPersonView {
  /** Where it stands */
  lonLat: LonLat;
  /** Metres above the ground (default 1.7) */
  height?: number;
  /** Degrees clockwise from north it looks to */
  bearing: number;
  /** Degrees from straight down: 90 level (the default), 180 straight up */
  pitch?: number;
  /** Vertical field of view, degrees (default 75) */
  fov?: number;
}

/**
 * The camera's gestures (`GeoMapOptions.gestures`, `GeoMap.setGestures`), as iTowns' and MapLibre's controls are set:
 * each one on or off (all on by default), their speeds (1 by default)
 */
export interface Gestures {
  /** A drag moves the map */
  dragPan?: boolean;
  /** A drag with the right button, Ctrl or Shift turns and tilts it */
  dragRotate?: boolean;
  /** That turn goes around what is under the pointer where it starts, a roof or a mesh as the relief; false: around
   * the screen center */
  rotateAroundPointer?: boolean;
  /** The wheel and the touchpad zoom (off: the page scrolls over the map) */
  scrollZoom?: boolean;
  /** A double click zooms in (Shift: out); off while a drawing takes double clicks */
  doubleClickZoom?: boolean;
  /** Two fingers pinch, turn and tilt */
  touch?: boolean;
  /** The keys, once the map has the focus (it is reached with Tab): arrows pan, Shift + arrows rotate and tilt, + and
   * - zoom (Shift: two levels), 0 faces north and levels the view; at street level (`setFirstPerson`), the arrows turn
   * the eye and W, A, S, D (Z, Q, S, D on an AZERTY keyboard: the keys' places) fly it forward, left, back and right, E
   * and Q (A on AZERTY) up and down, Shift four times as fast */
  keyboard?: boolean;
  /** A pan keeps going on release, slowing down */
  inertia?: boolean;
  /** How fast the wheel zooms, and a drag turns and tilts (multipliers) */
  zoomSpeed?: number;
  rotateSpeed?: number;
  /** How fast the eye flies at street level: metres a second at 10 m above the ground, more as it rises (multiplier;
   * default 1: 10 m/s there) */
  flySpeed?: number;
}

/** Layers shown on one side of a vertical line only (`GeoMap.setSwipe`) */
export interface SwipeOptions {
  /** CSS pixels from the left of the map */
  position: number;
  layers: readonly Layer[];
  /** The side they show on (default 'left') */
  side?: 'left' | 'right';
  /** Layers shown on the other side only: two meshes of the same place, each on its side, never drawn over each other */
  other?: readonly Layer[];
}

/** How the camera follows a model's instance (`GeoMap.follow`) */
export interface FollowOptions {
  /** The zoom it follows at (default the camera's) */
  zoom?: number;
  /** Its pitch (default the camera's) */
  pitch?: number;
  /** Turned with the instance, from behind it (default true); false: the camera's bearing kept, the instance in
   * the center */
  turn?: boolean;
}

/** Animation of a camera move */
export interface AnimationOptions {
  /** Milliseconds */
  duration?: number;
  /** Progress over time, both 0 to 1 */
  easing?: (t: number) => number;
}

export interface FlyToOptions extends AnimationOptions {
  /** How far the flight zooms out on its way, as MapLibre's `curve` (default 1.42) */
  curve?: number;
  /** Average speed in screens per second when `duration` is not given (default 1.2) */
  speed?: number;
}

/** A box to frame (`GeoMap.fitBounds`): on the ground, or in space from a bottom to a top altitude */
export interface FitBox {
  bounds: [west: number, south: number, east: number, north: number];
  /** Metres above the ellipsoid (default 0) */
  bottom?: number;
  /** Metres above the ellipsoid (default `bottom`): a building's roof, a pipe's top */
  top?: number;
}

export interface FitBoundsOptions extends FlyToOptions {
  /** Room left around the box, CSS pixels: one for all sides, or each (default 40) */
  padding?: number | { top?: number; right?: number; bottom?: number; left?: number };
  /** The camera's pitch and bearing there, degrees (default the current ones) */
  pitch?: number;
  bearing?: number;
  /** The closest zoom, for a small box (default the map's) */
  maxZoom?: number;
  /** A flight zooming out on its way (`flyTo`, a far box), else an ease (`easeTo`); `duration: 0` jumps */
  fly?: boolean;
}

/**
 * Tile grid of a raster's URL. 'mercator': Web Mercator (XYZ, WMTS PM), the engine's own. 'equirectangular':
 * longitudes and latitudes (Plate Carrée, EPSG:4326-like), two 256 px tiles side by side at level 0, rows from the
 * north (NASA's Trek WMTS, WorldCRS84Quad). A `TileGrid`: the tile matrices of a WMTS in any CRS (Lambert-93…), or a
 * WMS asked for each tile's box in its CRS. The last two are reprojected into Web Mercator tiles by the map's workers
 * (in the page with `workers: false`).
 */
export type RasterGrid = 'mercator' | 'equirectangular' | TileGrid;

/** The GPU memory of a map's layers (`GeoMap.memory`), bytes */
export interface MapMemory {
  /** What they may hold (`GeoMapOptions.memory`) */
  budget: number;
  /** What they hold: the tiles of the 3D Tiles, point clouds and vector tiles, the pools of the rasters' tiles (the
   * relief's included), each one's full from its creation */
  held: number;
  /** Each layer's, bottom first */
  layers: { layer: Layer; bytes: number }[];
}

/** What `RasterLayer.setStyle` changes */
export interface RasterStyle {
  opacity: number;
  /** 0 = greyscale, 1 = original colors */
  saturation: number;
}

/** Where a new layer goes: under `before`, or on top of the others (under the labels kept on top) */
export interface Placement {
  before?: Layer;
}

export interface RasterOptions extends Placement {
  /** Tile URL with {z}, {x} and {y} (256 px tiles), or a Cloud-Optimized GeoTIFF (`.tif`, `.tiff`: its overviews
   * chosen by the view, its tiles read by range requests and reprojected from its CRS); unused with a `loader` */
  url: string;
  /** The colors of a COG of one sample (elevations, a simulation's values): `[[value, color], …]` in its units (default
   * grey between the least and greatest values of its coarsest overview; bytes grey as they are) */
  ramp?: Ramp;
  /** The CRS of a COG whose CRS is not built in (`proj4('EPSG:2056')`, or a name registered) */
  crs?: CrsLike;
  /** Tile grid of `url` (default 'mercator'); with 'equirectangular', `minZoom` and `maxZoom` are levels of that
   * grid; with a `TileGrid`, they are map zooms, by default those its matrices span */
  grid?: RasterGrid;
  minZoom?: number;
  maxZoom?: number;
  opacity?: number;
  /** 0 = greyscale, 1 = original colors */
  saturation?: number;
  /** Side of the tiles' textures, pixels (default 256): more for sharper tiles drawn by a `loader` */
  size?: number;
  /** Draws each tile instead of fetching `url`: an image of `size` × `size`, null for nothing there; a rejection is
   * retried like a network error */
  loader?: (z: number, x: number, y: number, signal: AbortSignal) => Promise<ImageBitmap | null>;
  /** The server's blank tiles: answers of 200 for a place without data (white images past an orthophoto's border),
   * each its byte length and the FNV-1a 64 of its bytes in hexadecimal; such an answer counts as no tile (as a 404),
   * the coarser tile standing in. Only a body of one of these lengths is hashed */
  blankTiles?: { bytes: number; fnv1a: string }[];
  /** Credits of the tiles, HTML: shown by the attribution control while the layer is on the map */
  attribution?: string;
  /** Drawn on the ground (default true); false: only on the 3D layers it is draped on (`Tiles3dOptions.drape`), its
   * tiles still loaded as the ground's would be: a solar potential on the roofs only */
  ground?: boolean;
  /** Shown within polygons only, or outside them: on the ground and on what it is draped on (default everywhere) */
  mask?: RasterMask;
  /** Follows the map's time (`setTime`, `play`): `{time}` in `url` replaced by the time it shows, its tiles of the
   * time before drawn until those of the new one replace them */
  time?: RasterTime;
}

/** When a feature stands, by its properties (`time` of the feature layers, the extrusions and 3D Tiles): from the date
 * in `start` on, until the one in `end` (excluded); shown at the map's time only (`setTime`, `play`). A date is a year
 * (up to 9999), milliseconds since 1970 or a date in text (`'1889-03-31'`); a feature without one stands from always,
 * or for ever */
export interface FeatureTime {
  /** The property of the date it stands from: a building's construction */
  start?: string;
  /** The property of the date it stands until: its demolition */
  end?: string;
}

/** A raster of a series in time (`RasterOptions.time`): the orthophotos of several years, a model's hours */
export interface RasterTime {
  /** The times it has: the one shown is the latest at or before the map's (the first, before them all); without,
   * the map's time itself, as `format` gives it */
  times?: (Date | number)[];
  /** `{time}` as the server takes it (default the day, `YYYY-MM-DD` in UTC): an ISO time, a year, a layer's name */
  format?: (time: Date) => string;
}

/** Where a raster layer shows (`RasterOptions.mask`): its tiles left out are not fetched, those the polygons cross cut
 * along their edges, as sharp as the tiles' pixels */
/**
 * Where a raster layer shows (`RasterOptions.mask`): within polygons, or outside them with `outside` (a nautical chart
 * at sea, the polygons the land). GeoJSON polygons (`polygons`); the polygons of a vector tiles' source layer
 * (`vectorTiles`, `layer`, a MapLibre `filter`: a coastline, a municipality), drawn for each tile by their workers; the
 * alpha of another raster layer's tiles (`raster`). The tiles the mask leaves wholly out are not fetched
 */
export type RasterMask =
  | {
      /** Polygons in longitudes and latitudes, their holes left out, those that overlap joined: a geometry or
       * features, other geometries ignored */
      polygons: Geometry | FeatureData;
      outside?: boolean;
    }
  | {
      vectorTiles: VectorTiles;
      /** The source layer of its polygons (`water`, `landuse`…) */
      layer: string;
      /** A MapLibre filter of its features (`['==', ['get', 'class'], 'ocean']`) */
      filter?: Json;
      outside?: boolean;
    }
  | {
      /** Its tiles' alpha: shown where they are opaque; or, with `range`, its altitudes */
      raster: RasterLayer;
      /** Shown where the other raster's altitudes lie in this range (metres, inclusive): its tiles a relief's PNG in
       * `encoding` (land and sea from an elevation: `[0, 9000]`) */
      range?: [min: number, max: number];
      /** The other raster's encoding of its altitudes (default 'terrarium') */
      encoding?: PngEncoding;
      outside?: boolean;
    };

export interface NetworkStyle {
  /** Line width, CSS pixels, or zoom stops `[[zoom, width], …]` (default 2) */
  width: Size;
  /** Values above are drawn as unreached (default 1800) */
  max: number;
  /** Darker line every `contour` value units, 0 for none (default 0) */
  contour: number;
  opacity: number;
  /** Width of the halo drawn under the lines, CSS pixels or zoom stops, 0 for none (default 0): wide and faint, the
   * reached streets add up into a heat map that fills the blocks */
  halo: Size;
  /** Opacity of the halo at the middle of a line, fading quadratically to its sides (default 0.11) */
  haloOpacity: number;
  /** Colors from 0 to `max`: `[[fraction of max, color], …]` (default green to red) */
  ramp: Ramp | undefined;
  /** Color of the parts beyond `max` or unreached (default `rgba(140, 140, 140, 0.25)`) */
  unreachedColor: string;
  /** Share of `max` over which the colors fade out before it, 0 to 1 (default 0) */
  fade: number;
}

export interface NetworkOptions extends Partial<NetworkStyle>, Placement {
  /** Node coordinates in degrees: lon0, lat0, lon1, lat1… */
  nodes: Float64Array;
  /** Edges as node index pairs: a0, b0, a1, b1… */
  edges: Uint32Array;
  /** Line of each edge, from A to B: the points of edge e are `points[start[e] .. start[e + 1]]` (lon, lat pairs,
   * counted in points); with fewer than two points an edge is straight. Default: all straight. */
  lines?: { start: Uint32Array; points: Float64Array };
  /** Per edge, the cost of travelling it from A to B then from B to A, in value units (Infinity: closed that way;
   * closed both ways: not drawn). A point along an edge then takes the quickest way there, min(value(A) + cost from
   * A, value(B) + cost from B), as a travel time does. Without costs, values are interpolated along the edges. */
  costs?: Float32Array;
  /** Width factor of each edge (default 1): rail lines wider than streets */
  edgeWidths?: Float32Array;
}

export interface Tiles3dStyle {
  /** Screen-space error (CSS pixels) above which a tile is refined: 16 by default, lower is finer and heavier */
  maxScreenSpaceError: number;
  opacity: number;
  /** Size of the points of point cloud tiles (`.pnts`, glTF points), CSS pixels: 2 by default */
  pointSize?: number;
  /** A CSS color multiplying the textures of the meshes, the color of the untextured ones (buildings without
   * textures are light grey without it); none by default */
  color?: string;
  /** Each feature's color from its properties (a building's height, its use: a thematic map), in place of `color`: a
   * CSS color, or undefined for the layer's. Asked once for each feature of a tile, when the tile is first drawn, and
   * again for every tile when it changes (in React, keep the same function from one render to the next) */
  featureColor?: FeatureColor | undefined;
  /** Its features shown at the map's time only, by the dates of their properties (default all, whatever the time):
   * the buildings of a city as it grew */
  time?: FeatureTime | undefined;
}

/** A feature's color from its properties and its index in its tile (`Tiles3dStyle.featureColor`) */
export type FeatureColor = (properties: Record<string, unknown>, feature: number) => string | undefined;

export interface Tiles3dOptions extends Partial<Tiles3dStyle>, Placement {
  /** URL of a `tileset.json` (3D Tiles 1.0 b3dm, i3dm, cmpt and pnts, 1.1 glb meshes and points, external tilesets) */
  url: string;
  /** Its heights are altitudes above the geoid (NGF-IGN69), as the IGN's Bâtiments 3D, rather than above the
   * ellipsoid (3D Tiles as specified): each tile raised by the French geoid, onto the IGN relief (default false) */
  geoid?: boolean;
  /** The walls of its untextured meshes show windows: glass by day, some lit at night (`setFacades`; default false) */
  facades?: boolean;
  /** Its opaque JPEG and PNG textures (a photomesh's) compressed for the GPU in the decoding workers, BC1 or else ETC1:
   * an eighth of their memory, a slight loss (default true; false keeps them RGBA8, exactly as decoded) */
  compressTextures?: boolean;
  /** A raster layer draped on its meshes (`setDrape`): an ortho or a solar potential on the roofs */
  drape?: Drape | undefined;
}

/** A raster layer draped on a 3D layer's faces (3D Tiles, extrusions, a vector tiles layer's buildings, models), as
 * Cesium's imagery on 3D Tiles: each point of a face takes the raster's color where it stands (its longitude and
 * latitude, whatever its height) */
export interface Drape {
  /** The raster layer, on the same map (with `ground: false`, on the 3D layers only) */
  raster: RasterLayer;
  /** 'up': the faces looking up, the roofs (default); 'all': the walls too, the raster stretched down them */
  faces?: 'up' | 'all';
  /** 0 to 1 (default 1), times the raster layer's opacity */
  opacity?: number;
}

export interface MapPointerEvent {
  point: Point;
  /** Undefined above the horizon */
  lonLat: LonLat | undefined;
}

/** What 'hoverfeature' found under the pointer */
export interface MapHoverFeatureEvent extends MapPointerEvent {
  /** The feature under the pointer (see `GeoMap.pickFeature`), undefined if none */
  hit: FeatureHit | undefined;
}

/** The GPU time of a frame (`GeoMap.gpuTimings`), in all and by part (ms) */
export interface MapGpuTimings {
  /** The frame's number */
  frame: number;
  ms: number;
  /** The backdrop (sky, globe), the ground (the raster layers over the relief), each layer (with its handle), the
   * shadows, the panorama, the viewshed */
  parts: {
    part: 'backdrop' | 'ground' | 'layer' | 'shadows' | 'panorama' | 'viewshed' | 'projectors' | 'effects';
    layer?: Layer;
    ms: number;
  }[];
}

/** How long `GeoMap.report` records: `seconds` (default 5), the map moved meanwhile to measure its frames */
export interface MapReportOptions {
  seconds?: number;
}

/** Milliseconds: the mean, the median, the 95th percentile, the worst */
export interface MapReportSpread {
  mean: number;
  median: number;
  p95: number;
  worst: number;
}

/** A server the map fetched from while it recorded: its requests, bytes (0 where it hides them: no
 * `Timing-Allow-Origin`), failures, durations (ms); `wms`: some were WMS `GetMap` */
export interface MapReportHost {
  host: string;
  requests: number;
  bytes: number;
  failed: number;
  ms: MapReportSpread;
  wms: boolean;
}

/** A layer as it was at the end of the report: its kind, its mean GPU time a frame (ms, where measured), the GPU
 * memory it holds (bytes) and its counters (its `stats()`, the raster layers' `GeoMap.stats`) */
export interface MapReportLayer {
  layer: Layer;
  kind: string;
  gpuMs?: number;
  bytes?: number;
  stats?: RasterLayerStats | Tiles3dStats | PointCloudStats | NetworkStats;
}

/** What holds a map back (`MapReport.limit`): `'gpu'`, the frames wait on the GPU; `'main-thread'`, on the engine's
 * work or the page's long tasks; `'network'`, the frames are fine but the data waits on its servers; `'other'`, the
 * frames are slow with neither the GPU nor the main thread busy: the page's own work between frames, the browser
 * slowing the tab down, the machine busy with something else; `'none'`, nothing */
export interface MapReportLimit {
  by: 'gpu' | 'main-thread' | 'network' | 'other' | 'none';
  message: string;
}

/** A cause of slowness the report found: what it is, how bad, what to do about it, and its layer if it has one */
export interface MapReportCause {
  code:
    | 'slow-frames'
    | 'gpu-bound'
    | 'cpu-bound'
    | 'gpu-layer'
    | 'long-tasks'
    | 'still-frames'
    | 'slow-server'
    | 'wms'
    | 'failed-requests'
    | 'heavy-requests'
    | 'many-tiles'
    | 'rasters-waiting'
    | 'memory-full'
    | 'webgl2';
  severity: 'high' | 'medium' | 'low';
  message: string;
  remedy: string;
  layer?: Layer;
}

/**
 * Where a map spent its time while `GeoMap.report` recorded: its frames (their intervals while drawn one after the
 * other, the engine's time on the main thread, those drawn while nothing changed), its GPU time by part (WebGPU with
 * `timestamp-query`, the last third of the recording), the main thread's long tasks (Chromium), the requests of the
 * page and its workers by server, its layers, its GPU memory, and the causes found with what to do. `JSON.stringify`
 * gives it whole, its layers by id and kind, for an issue.
 */
export interface MapReport {
  seconds: number;
  renderer: 'webgpu' | 'webgl2';
  frames: {
    count: number;
    /** Frames a second while drawn one after the other (from their mean interval: frames alternating between one and
     * two refreshes count both), 0 if the map stood still */
    fps: number;
    interval: MapReportSpread;
    /** The engine's work on the main thread a frame */
    cpuMs: MapReportSpread;
    /** Frames drawn with the camera still and nothing loading */
    still: number;
  };
  gpu?: {
    frames: number;
    /** The parts' mean a frame: on a GPU drawing by tiles (Apple's), more than the frame */
    ms: number;
    parts: MapGpuTimings['parts'];
  };
  longTasks?: { count: number; ms: number; worst: number };
  requests: { count: number; bytes: number; failed: number; hosts: MapReportHost[] };
  layers: MapReportLayer[];
  memory: { budget: number; held: number };
  /** What holds the map back, in a word and a sentence with its numbers */
  limit: MapReportLimit;
  causes: MapReportCause[];
  toJSON(): unknown;
}

/** What a pick looks at: within `radius` CSS pixels of the point (default 0), among `layers` (default every layer;
 * the others hide nothing) */
export interface PickOptions {
  radius?: number;
  layers?: readonly Layer[];
}

/** A picked feature: its layer handle, its index there and, for line, circle, fill, extrusion, point cloud and 3D
 * Tiles layers, the feature itself (a building of 3D Tiles with its properties); for a custom layer that picks, what
 * its `pick` answers there (`isard/three`: three's nearest `Intersection`) */
export interface FeatureHit {
  layer: Layer;
  index: number;
  feature: Feature | undefined;
  object?: unknown;
}

export interface MapEvents {
  /** The camera started moving (a gesture, an animation or `setCamera`) */
  movestart: Camera;
  /** The camera moved */
  move: Camera;
  /** The camera stopped: no gesture held, no animation running */
  moveend: Camera;
  /** The map changed size (CSS pixels) */
  resize: { width: number; height: number };
  /** The pointer moved over the map (at most once per frame, not while dragging) */
  hover: MapPointerEvent;
  /** What is under the pointer, picked without stalling the GPU: a frame or two after 'hover', only while listened to
   * (radius and layers in `GeoMap.hoverPicking`) */
  hoverfeature: MapHoverFeatureEvent;
  /** Click without drag */
  click: MapPointerEvent;
  /** A frame was drawn; duration of the engine call in milliseconds */
  render: { ms: number };
  /** The map's quality changed, by `setQuality` or stepped down by `'auto'` */
  quality: { quality: Quality };
  /** The WebGPU device was lost (a phone taking its memory back, the GPU process gone): the map made again at once,
   * lighter (`recovery`): `'lighter'`, the low quality and half the GPU memory budget (the first loss); `'webgl2'`,
   * through the WebGL2 fallback (a loss after it, or no new WebGPU device). `losses`: how many so far */
  gpulost: { reason: string; message: string; losses: number; recovery: 'lighter' | 'webgl2' };
  /** Everything in view is loaded and drawn, nothing moves: the end of a load, once after each change (as MapLibre's
   * `idle`). Tiles requested by the first frame count, so it never fires before they arrive. */
  idle: Record<string, never>;
  /** The pointer left the canvas (a mouse going out of the map, or onto a control or marker) */
  leave: Record<string, never>;
  /** The clipping volume moved or was sized by its handles (`ClipVolume.handles`): the volume now set */
  clipvolume: ClipVolume;
  /** The map's time changed (`setTime`, once a frame while it runs), or its clock started or stopped (`play`,
   * `pause`) */
  time: { time: Date; playing: boolean };
}

/** How the map's clock runs (`GeoMap.play`) */
export interface ClockOptions {
  /** The map's milliseconds a millisecond of the page: 3600 an hour a second (default 1, or the one set before) */
  speed?: number;
  /** The times it runs between, and the times `setTime` is held within (default none, or the one set before) */
  range?: [start: Date | number, end: Date | number];
  /** At the end of the range, it starts again from its start rather than stopping (default true) */
  loop?: boolean;
  /** Times it steps through one after the other, each held `hold` milliseconds of the page, in place of running at its
   * speed: a series of irregular dates (photos of 1950, 2000, 2006…) shown each in turn, not years of nothing between
   * them. Its range is from the first to the last unless one is given; `[]` runs at its speed again */
  steps?: readonly (Date | number)[];
  /** Milliseconds of the page each step is held (default 1500) */
  hold?: number;
}

/** What a layer handle needs from its map */
export interface LayerHost {
  readonly engine: Engine;
  requestRender(): void;
  /** Forgets a removed layer */
  detach(layer: Layer): void;
  /** Moves a layer under `before`, or on top */
  moveLayer(layer: Layer, before: Layer | undefined): void;
  /** A layer created again in the engine (new id): put at the place of its old id, which is removed */
  replaceLayer(layer: Layer, old: number): void;
  /** Resolves once the map is idle (everything in view loaded and drawn) */
  whenIdle(): Promise<void>;
  /** The map's clock: the time the layers that follow it show */
  readonly clock: Clock;
  /** Whether the map draws in the page's frame `now` (`targetFrameRate`): the layers' own animations step in those only */
  frameDue(now: number): boolean;
  /** Work the map waits on before it is idle (`GeoMap.track`) */
  track<T>(work: Promise<T>): Promise<T>;
  /** What its quality draws (`GeoMap.setQuality`) */
  readonly quality: QualitySettings;
}
