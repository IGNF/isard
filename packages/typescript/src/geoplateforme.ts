/**
 * The Géoplateforme's data (IGN, France; open, no key): its WMTS and WMS rasters as raster layers, its WFS features as
 * GeoJSON. Its basemaps, hillshade, terrain model and vector styles are named options of the map (`'ign-plan'`,
 * `hillshade`, `terrain: 'ign'`, `PLAN_STYLES`); the rasters credit the IGN by themselves.
 */

import type { TileGrid, TileMatrix } from './basemap/grid.ts';
import { decode } from './basemap/mvt.ts';
import type { Style } from './basemap/vectorstyle.ts';
import type { ExtrusionOptions } from './layers/extrusions.ts';
import type { FeatureCollection, Properties } from './layers/features.ts';
import type { PointCloudFile, PointCloudFiles, PointCloudOptions } from './layers/pointclouds.ts';
import type { GeoMapOptions, RasterOptions, Tiles3dOptions } from './types.ts';
import { fetchOk, httpError, request } from './util/fetch.ts';
import { isRecord } from './util/guards.ts';

/** Credits of the Géoplateforme's data: its basemaps, hillshade, terrain model, rasters and features */
export const IGN_ATTRIBUTION =
  '<a href="https://www.ign.fr/">© IGN</a> – <a href="https://geoservices.ign.fr/">Géoplateforme</a>';

/** France (metropolitan, Corsica included) in longitudes and latitudes, where the Géoplateforme's Lambert-93 layers
 * lie */
const FRANCE: [number, number, number, number] = [-5.5, 41, 10, 51.5];

/**
 * The Géoplateforme's Lambert-93 tile matrix sets of 5 and 10 cm (`2154_10cm_6_20`, `2154_5cm_6_22`…: one pyramid,
 * 209 715.2 m per pixel at level 0, halved at each level, from the corner (0, 12 000 000)), levels `min` to `max`, over
 * France
 */
export const lambert93Grid = (name: string, min: number, max: number): TileGrid => {
  const matrices = Array.from({ length: Math.max(0, max - min + 1) }, (_, i): TileMatrix => {
    const level = min + i;

    return { id: level, resolution: 209715.2 / 2 ** level, origin: [0, 12000000] };
  });

  return { crs: 'EPSG:2154', matrices, bounds: FRANCE, name };
};

/** The Géoplateforme's WMTS answers 200 with a white image (not a 404) where a layer has no data inside its extent:
 * the Swiss side of the Jura at level 13 and over in the orthophotos, the sea round Corsica… Those images, one per
 * format, count as no tile: the coarser tile (the worldwide imagery under level 13) stands in. A uniform sea tile has
 * the same length as the white JPEG, not its bytes */
const GEOPLATEFORME_BLANK_TILES = [
  { bytes: 1651, fnv1a: '941c1842db20164b' },
  { bytes: 755, fnv1a: '098b3fa2ebc9f180' },
];

/**
 * A layer of the Géoplateforme's WMTS as raster options for `addRaster`, crediting the IGN:
 * `geoplateformeWmts('ORTHOIMAGERY.ORTHOPHOTOS', { format: 'image/jpeg' })`. The layer names are those of its
 * capabilities (https://data.geopf.fr/wmts?SERVICE=WMTS&REQUEST=GetCapabilities). In its Web Mercator grid (`PM`) by
 * default, or one with some of its levels (`matrixSet: 'PM_0_18'`, the deepest the layer's `maxZoom`); a Lambert-93
 * layer in its matrix set (`matrixSet: '2154_10cm_6_20'`, a set of 5 or 10 cm, read from the capabilities) or another
 * `grid` (from `wmtsGrid`, its set named) is reprojected by the map
 */
export const geoplateformeWmts = (
  layer: string,
  options: { format?: string; style?: string; matrixSet?: string } & Omit<RasterOptions, 'url'> = {},
): RasterOptions => {
  const { format = 'image/png', style = 'normal', matrixSet, ...raster } = options;
  const set = (typeof raster.grid === 'object' ? raster.grid.name : undefined) ?? matrixSet ?? 'PM';
  const lambert = /^2154_(?:5|10)cm_(\d+)_(\d+)$/.exec(set);
  // Web Mercator, all its levels or some (`PM_0_18`: the layers of LiDAR HD)
  const mercator = /^PM(?:_(\d+)_(\d+))?$/.exec(set);

  if (lambert && raster.grid === undefined) raster.grid = lambert93Grid(set, Number(lambert[1]), Number(lambert[2]));
  else if (!mercator && raster.grid === undefined) {
    throw new Error(`isard: the grid of the matrix set ${set}: wmtsGrid(capabilities, '${layer}', '${set}')`);
  }

  return {
    ...(raster.grid === undefined ? { maxZoom: Number(mercator?.[2] ?? 19) } : {}),
    attribution: IGN_ATTRIBUTION,
    blankTiles: GEOPLATEFORME_BLANK_TILES,
    ...raster,
    url:
      `https://data.geopf.fr/wmts?SERVICE=WMTS&REQUEST=GetTile&VERSION=1.0.0&STYLE=${encodeURIComponent(style)}` +
      `&TILEMATRIXSET=${encodeURIComponent(set)}&TILEMATRIX={z}&TILEROW={y}&TILECOL={x}` +
      `&LAYER=${encodeURIComponent(layer)}&FORMAT=${format}`,
  };
};

/**
 * Layers of the Géoplateforme's WMS (raster, `wms-r`) as raster options for `addRaster`, crediting the IGN: 256 px
 * images of each tile, transparent where empty. `geoplateformeWms('CADASTRALPARCELS.PARCELLAIRE_EXPRESS')`. Asked for
 * in EPSG:3857, or in `crs` (`'EPSG:2154'`: the box of each tile in Lambert-93, at the tile's `size`, reprojected by
 * the map; `'EPSG:4326'` is asked for as CRS:84, longitude first)
 */
export const geoplateformeWms = (
  layers: string,
  options: { format?: string; styles?: string; crs?: string } & Omit<RasterOptions, 'url'> = {},
): RasterOptions => {
  const { format = 'image/png', styles = '', crs = 'EPSG:3857', ...raster } = options;
  const projected = crs !== 'EPSG:3857';
  // WMS 1.3 puts the latitude first in EPSG:4326; {bbox} is x, y
  const asked = crs === 'EPSG:4326' ? 'CRS:84' : crs;

  return {
    maxZoom: 20,
    attribution: IGN_ATTRIBUTION,
    ...(projected ? { grid: { crs, ...(crs === 'EPSG:2154' ? { bounds: FRANCE } : {}) } } : {}),
    ...raster,
    url:
      `https://data.geopf.fr/wms-r/wms?SERVICE=WMS&VERSION=1.3.0&REQUEST=GetMap&CRS=${asked}&BBOX={bbox}` +
      // Reprojected, the image of each tile at its size
      `&${projected ? 'WIDTH={width}&HEIGHT={height}' : 'WIDTH=256&HEIGHT=256'}&TRANSPARENT=TRUE` +
      `&LAYERS=${encodeURIComponent(layers)}` +
      `&STYLES=${encodeURIComponent(styles)}&FORMAT=${format}`,
  };
};

/** Features the Géoplateforme's WFS returns per request at most */
const WFS_PAGE = 5000;

/** A page of WFS features in GeoJSON, with the number of features matched (a string from some servers) */
type WfsPage<P> = FeatureCollection<P> & { numberMatched?: number | string };

const isWfsPage = <P>(value: unknown): value is WfsPage<P> =>
  typeof value === 'object' && value !== null && 'features' in value && Array.isArray(value.features);

/**
 * Features of the Géoplateforme's WFS in a box (west, south, east, north, degrees), as GeoJSON in longitudes and
 * latitudes: `await geoplateformeWfs('BDTOPO_V3:batiment', [2.41, 48.84, 2.43, 48.85])`. At most `count` features
 * (default 50 000), asked by pages of 5000: the first one tells how many there are, the others are asked together.
 * The type names are those of its capabilities (BD TOPO, ADMIN EXPRESS…). With `srsName` (`'EPSG:2154'`), the
 * features come in that CRS (the box stays in degrees), the collection naming it in its `crs` member: the feature
 * layers reproject it by themselves
 */
export const geoplateformeWfs = async <P = Properties>(
  typeName: string,
  [west, south, east, north]: [number, number, number, number],
  options: { count?: number; signal?: AbortSignal; srsName?: string } = {},
): Promise<FeatureCollection<P>> => {
  const limit = Math.max(1, options.count ?? 50_000);
  const page = async (start: number, count: number) => {
    const url = new URL('https://data.geopf.fr/wfs/ows');

    url.search = new URLSearchParams({
      SERVICE: 'WFS',
      VERSION: '2.0.0',
      REQUEST: 'GetFeature',
      TYPENAMES: typeName,
      OUTPUTFORMAT: 'application/json',
      SRSNAME: options.srsName ?? 'EPSG:4326',
      // WFS 2.0 in EPSG:4326: latitude first
      BBOX: `${south},${west},${north},${east},urn:ogc:def:crs:EPSG::4326`,
      COUNT: String(count),
      // The first page as a single request always was
      ...(start > 0 ? { STARTINDEX: String(start) } : {}),
    }).toString();

    const response = await fetchOk(url, options.signal ? { signal: options.signal } : {});

    const json: unknown = await response.json();

    if (!isWfsPage<P>(json)) throw new Error(`isard: ${typeName}: not a GeoJSON feature collection`);

    return json;
  };
  const first = await page(0, Math.min(WFS_PAGE, limit));
  const matched = Number(first.numberMatched);
  const total = Math.min(Number.isFinite(matched) ? matched : 0, limit);

  if (first.features.length < WFS_PAGE || total <= first.features.length) return first;

  const starts = Array.from(
    { length: Math.ceil((total - first.features.length) / WFS_PAGE) },
    (_, i) => first.features.length + i * WFS_PAGE,
  );
  const rest = await Promise.all(starts.map((start) => page(start, Math.min(WFS_PAGE, total - start))));
  // Pages may overlap where the server's order shifts: each feature once, by its id
  const seen = new Set<unknown>();
  const features = [first, ...rest]
    .flatMap((r) => r.features)
    .filter((f) => f.id === undefined || (!seen.has(f.id) && seen.add(f.id) !== undefined));

  return { ...first, features };
};

/** Kilometres from the camera's center the LiDAR HD tiles are asked within: beyond, the view's horizon */
const LIDAR_HD_REACH_KM = 4;

/**
 * The tiles of LiDAR HD as vector tiles, those cartes.gouv.fr shows (from zoom 10): a polygon each, its COPC file's
 * URL (`url`). Read at `LIDAR_HD_TILES_ZOOM` (tiles of 4 to 5 km over France, some 50 KB: nine at most
 * over the reach), the last `LIDAR_HD_TILES_KEPT` kept decoded
 */
const LIDAR_HD_TILES = 'https://data.geopf.fr/tms/1.0.0/IGNF_NUAGES-DE-POINTS-LIDAR-HD-produit';
const LIDAR_HD_TILES_LAYER = 'nuage_dalle';
const LIDAR_HD_TILES_ZOOM = 12;
const LIDAR_HD_TILES_KEPT = 32;
const lidarHdTiles = new Map<string, Promise<PointCloudFile[]>>();

/** The files of a vector tile of LiDAR HD (`LIDAR_HD_TILES`): their URL and their polygon's box (degrees); none
 * where there is no tile (404) */
const lidarHdTile = async (z: number, x: number, y: number): Promise<PointCloudFile[]> => {
  const url = `${LIDAR_HD_TILES}/${z}/${x}/${y}.pbf`;
  const response = await request(url);

  if (response.status === 404) return [];
  if (!response.ok) throw httpError(url, response.status);

  const layer = decode(new Uint8Array(await response.arrayBuffer()), new Set([LIDAR_HD_TILES_LAYER])).get(
    LIDAR_HD_TILES_LAYER,
  );
  const n = 2 ** z;
  const lon = (u: number) => ((x + u / (layer?.extent ?? 4096)) / n) * 360 - 180;
  const lat = (v: number) =>
    (Math.atan(Math.sinh(Math.PI * (1 - (2 * (y + v / (layer?.extent ?? 4096))) / n))) * 180) / Math.PI;

  return (layer?.features ?? []).flatMap((feature): PointCloudFile[] => {
    const file = feature.properties.url;
    const points = feature.geometry.flatMap((ring) => Array.from(ring));
    const us = points.filter((_, i) => i % 2 === 0);
    const vs = points.filter((_, i) => i % 2 === 1);

    if (typeof file !== 'string' || us.length === 0) return [];

    return [
      { url: file, bbox: [lon(Math.min(...us)), lat(Math.max(...vs)), lon(Math.max(...us)), lat(Math.min(...vs))] },
    ];
  });
};

/** A tile's files, from the tiles kept decoded or asked for (a failed one forgotten, to be asked again). Shared by the
 * lookups that need it, a tile is not aborted with the one that asked for it first: the next lookup, which aborted
 * that one, may want it too */
const keptLidarHdTile = (z: number, x: number, y: number): Promise<PointCloudFile[]> => {
  const key = `${z}/${x}/${y}`;
  const kept = lidarHdTiles.get(key);

  if (kept) {
    // The most recent last
    lidarHdTiles.delete(key);
    lidarHdTiles.set(key, kept);

    return kept;
  }

  const asked = lidarHdTile(z, x, y);

  lidarHdTiles.set(key, asked);
  asked.catch(() => lidarHdTiles.delete(key));
  [...lidarHdTiles.keys()].slice(0, Math.max(0, lidarHdTiles.size - LIDAR_HD_TILES_KEPT)).forEach((old) => {
    lidarHdTiles.delete(old);
  });

  return asked;
};

/** The survey blocks of LiDAR HD as vector tiles (`nuage_bloc`, zoom 1 to 10), cartes.gouv.fr's at a smaller scale */
const LIDAR_HD_BLOCKS = 'https://data.geopf.fr/tms/1.0.0/IGNF_NUAGES-DE-POINTS-LIDAR-HD-chantier';

/**
 * The footprints of LiDAR HD, as cartes.gouv.fr shows them: MapLibre styles for `map.vectorTiles({ style })`, one for
 * each source (a style's tiles come from its first vector source). `blocks`: its survey blocks, outlined, filled over
 * the whole country (the fill fading out from zoom 8 to 11); `tiles`: its tiles of a square kilometre, outlined from
 * zoom 11 (drawn with `raster({ minZoom: 11 })`, nothing asked above). Where the survey is, under its points
 * (`lidarHd()`, from zoom 14). No layer stops at a zoom: a tilted view draws tiles of several levels, and a layer
 * shown at some of them only would draw them as a patchwork
 */
export const LIDAR_HD_FOOTPRINTS: { blocks: Style; tiles: Style } = {
  blocks: {
    version: 8,
    sources: { blocks: { type: 'vector', tiles: [`${LIDAR_HD_BLOCKS}/{z}/{x}/{y}.pbf`], minzoom: 1, maxzoom: 10 } },
    layers: [
      {
        id: 'blocks',
        type: 'fill',
        source: 'blocks',
        'source-layer': 'nuage_bloc',
        paint: { 'fill-color': '#e8590c', 'fill-opacity': ['interpolate', ['linear'], ['zoom'], 8, 0.12, 11, 0] },
      },
      {
        id: 'blocks-outline',
        type: 'line',
        source: 'blocks',
        'source-layer': 'nuage_bloc',
        paint: { 'line-color': '#e8590c', 'line-width': 1.5 },
      },
    ],
  },
  tiles: {
    version: 8,
    sources: { tiles: { type: 'vector', tiles: [`${LIDAR_HD_TILES}/{z}/{x}/{y}.pbf`], minzoom: 10, maxzoom: 16 } },
    layers: [
      {
        id: 'tiles',
        type: 'line',
        source: 'tiles',
        'source-layer': LIDAR_HD_TILES_LAYER,
        minzoom: 11,
        paint: { 'line-color': '#e8590c', 'line-width': 0.75, 'line-opacity': 0.7 },
      },
    ],
  },
};

/** The Web Mercator tile at a zoom over a longitude and latitude */
const tileAt = (z: number, lon: number, lat: number): [number, number] => {
  const n = 2 ** z;
  const sin = Math.sin((Math.max(-85.05, Math.min(85.05, lat)) * Math.PI) / 180);

  return [
    Math.min(n - 1, Math.max(0, Math.floor(((lon + 180) / 360) * n))),
    Math.min(n - 1, Math.max(0, Math.floor((0.5 - Math.log((1 + sin) / (1 - sin)) / (4 * Math.PI)) * n))),
  ];
};

/**
 * The tiles of the IGN's LiDAR HD over a box, near a center (`LIDAR_HD_REACH_KM`): their COPC files and boxes, from
 * the vector tiles of the tiles' polygons cartes.gouv.fr shows (`IGNF_NUAGES-DE-POINTS-LIDAR-HD-produit`), each file
 * once. The `files` of `lidarHd()`
 */
export const lidarHdFiles: PointCloudFiles = async ([west, south, east, north], { center: [lon, lat], signal }) => {
  const dLat = LIDAR_HD_REACH_KM / 111.32;
  const dLon = dLat / Math.max(0.1, Math.cos((lat * Math.PI) / 180));
  const near: [number, number, number, number] = [
    Math.max(west, lon - dLon),
    Math.max(south, lat - dLat),
    Math.min(east, lon + dLon),
    Math.min(north, lat + dLat),
  ];

  if (near[0] >= near[2] || near[1] >= near[3]) return [];

  const z = LIDAR_HD_TILES_ZOOM;
  const [x0, y0] = tileAt(z, near[0], near[3]);
  const [x1, y1] = tileAt(z, near[2], near[1]);
  const tiles = await Promise.all(
    Array.from({ length: (x1 - x0 + 1) * (y1 - y0 + 1) }, (_, i) =>
      keptLidarHdTile(z, x0 + (i % (x1 - x0 + 1)), y0 + Math.floor(i / (x1 - x0 + 1))),
    ),
  );
  // A lookup aborted meanwhile (the camera moved again) gives nothing
  signal.throwIfAborted();

  // A tile's polygon cut by the vector tiles' edges: its parts' boxes put together
  const files = new Map<string, PointCloudFile['bbox']>();

  tiles.flat().forEach(({ url, bbox: [w, s, e, n] }) => {
    const seen = files.get(url);

    files.set(
      url,
      seen ? [Math.min(seen[0], w), Math.min(seen[1], s), Math.max(seen[2], e), Math.max(seen[3], n)] : [w, s, e, n],
    );
  });

  return [...files]
    .filter(([, [w, s, e, n]]) => w < near[2] && e > near[0] && s < near[3] && n > near[1])
    .map(([url, bbox]) => ({ url, bbox }));
};

/**
 * The IGN's LiDAR HD over France as one point cloud (`addPointCloud(lidarHd())`): its COPC tiles of a square
 * kilometre over the view (`lidarHdFiles`) opened as the camera moves, the nearest the center first, traversed as one
 * (one point budget, the Géoplateforme's rate of requests); from zoom 14, colored by class, shaded by Eye-Dome
 * Lighting. The options given win (`minZoom`, `maxFiles`, the style). Licence Ouverte (Etalab 2.0): credit the IGN
 */
export const lidarHd = (options: Omit<PointCloudOptions, 'url' | 'files'> = {}): PointCloudOptions => ({
  files: lidarHdFiles,
  minZoom: 14,
  colorBy: 'classification',
  edl: true,
  ...options,
});

/** Map presets over France, the IGN's data in a word: spread into `GeoMap.create`'s options or named by `preset` */
export const IGN_PRESETS = {
  /** PLAN IGN (vector, grey) seen from above */
  ign: { basemap: 'ign-plan-grey-vector', projection: 'mercator' },
  /** PLAN IGN over the IGN relief (RGE ALTI), for 3D: buildings, meshes, viewsheds */
  'ign-3d': { basemap: 'ign-plan-grey-vector', terrain: { model: 'ign' }, projection: 'mercator', pitch: 55 },
  /** The IGN orthophotos over the IGN relief */
  'ign-ortho-3d': { basemap: 'ign-ortho', terrain: { model: 'ign' }, projection: 'mercator', pitch: 55 },
} as const satisfies Record<string, GeoMapOptions>;

/** A preset of `IGN_PRESETS` by name */
export type IgnPreset = keyof typeof IGN_PRESETS;

/** The IGN's Bâtiments 3D (France, 3D Tiles 1.1): its tileset */
export const BATIMENTS_3D_URL = 'https://prd-ign-mut-bat3.s3.sbg.io.cloud.ovh.net/tileset.json';

/**
 * The IGN's Bâtiments 3D as a 3D Tiles layer, ready for `map.addTiles3d`: their heights are altitudes (NGF-IGN69),
 * raised by the geoid onto the IGN relief (`terrain: { model: 'ign' }`: on a flat map, they stand some 40 metres over
 * it); untextured, colored and shaded; picked with their BD TOPO attributes
 * (`cleabs`, `hauteur`, `nature`, `usage_1`…). A beta: its server answers the pages of a few origins only (the IGN's
 * sites, isard's documentation); from another, through a proxy (`url`)
 */
export const batiments3d = (options: Partial<Tiles3dOptions> = {}): Tiles3dOptions => {
  return { url: BATIMENTS_3D_URL, geoid: true, color: '#e4e1d8', maxScreenSpaceError: 16, ...options };
};

/** What a building of the BD TOPO gives its extrusion: its height to the eaves (`hauteur`), the altitudes of its foot,
 * its eaves and its ridge (metres; the ridge's known in some places only) */
export interface BdTopoBuilding {
  hauteur: number | null;
  altitude_minimale_sol?: number | null;
  altitude_minimale_toit?: number | null;
  altitude_maximale_toit?: number | null;
}

/** Metres under which a BD TOPO roof, from its eaves to its ridge, is drawn flat */
const FLAT_ROOF_METRES = 0.5;

/** A BD TOPO building's roof over its eaves (metres, from its ridge's and its eaves' altitudes), undefined unknown */
const roofOver = (p: BdTopoBuilding): number | undefined => {
  const [eaves, ridge] = [p.altitude_minimale_toit, p.altitude_maximale_toit];

  return typeof eaves === 'number' && typeof ridge === 'number' && ridge >= eaves ? ridge - eaves : undefined;
};

/**
 * A BD TOPO building's height, roof and roof height as `addExtrusions` takes them: raised to its ridge, its roof as
 * high as from its eaves to its ridge (flat under half a metre), where the BD TOPO gives its ridge's altitude (most of
 * the towns, not Paris yet); else to its `hauteur` (`defaultHeight` without one), its roof generated from its outline
 * within it
 */
export const bdtopoRoofs = (
  defaultHeight = 6,
): Pick<ExtrusionOptions<BdTopoBuilding>, 'height' | 'roof' | 'roofHeight'> => ({
  height: (p) => (p.hauteur ?? defaultHeight) + (roofOver(p) ?? 0),
  roof: (p) => {
    const over = roofOver(p);

    return over === undefined || over >= FLAT_ROOF_METRES ? 'generated' : 'flat';
  },
  roofHeight: (p) => roofOver(p) ?? Number.NaN,
});

/**
 * The BD TOPO buildings of a box (west, south, east, north, degrees) as an extrusion layer, ready for
 * `map.addExtrusions`: from the Géoplateforme's WFS, raised to their ridge under a roof of its height where the BD
 * TOPO gives it (`bdtopoRoofs`), else to their `hauteur` (`defaultHeight` without one)
 */
export const bdtopoBuildings = async (
  box: [number, number, number, number],
  options: Partial<ExtrusionOptions<BdTopoBuilding>> & { defaultHeight?: number; signal?: AbortSignal } = {},
): Promise<ExtrusionOptions<BdTopoBuilding>> => {
  const { defaultHeight = 6, signal, ...style } = options;
  const data = await geoplateformeWfs<BdTopoBuilding>('BDTOPO_V3:batiment', box, signal ? { signal } : {});

  return { data, ...bdtopoRoofs(defaultHeight), color: '#e4e1d8', ...style };
};

/** A place the Géoplateforme's geocoding found: its label, position and kind */
export interface GeocodedPlace {
  /** The full label (`10 Rue de Rivoli, 75004 Paris`) */
  label: string;
  lonLat: [lon: number, lat: number];
  /** `'address'` (a street address), `'place'` (a place name: a town, a monument, a summit) or `'coordinates'` (typed
   * in the search bar) */
  kind: 'address' | 'place' | 'coordinates';
}

const GEOCODING_URL = 'https://data.geopf.fr/geocodage/completion';

/** One result of the completion service: what is read of it, checked (JSON from elsewhere) */
const isCompletion = (value: unknown): value is { fulltext: string; x: number; y: number; kind?: unknown } =>
  isRecord(value) && typeof value.fulltext === 'string' && Number.isFinite(value.x) && Number.isFinite(value.y);

/**
 * Places of France matching `text` as it is typed, from the Géoplateforme's completion service (addresses and place
 * names, no key), the best first; an empty list for a text under 3 characters
 */
export const geoplateformeGeocode = async (
  text: string,
  options: { count?: number; signal?: AbortSignal } = {},
): Promise<GeocodedPlace[]> => {
  if (text.trim().length < 3) return [];

  const url = `${GEOCODING_URL}?text=${encodeURIComponent(text)}&type=StreetAddress,PositionOfInterest&maximumResponses=${options.count ?? 10}`;
  const response = await fetchOk(url, options.signal ? { signal: options.signal } : {});

  const json: unknown = await response.json();
  const results = isRecord(json) && Array.isArray(json.results) ? json.results : [];

  return results.filter(isCompletion).map((r) => ({
    label: r.fulltext,
    lonLat: [r.x, r.y],
    kind: r.kind === 'StreetAddress' || r.kind === 'housenumber' || r.kind === 'street' ? 'address' : 'place',
  }));
};
