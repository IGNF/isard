/**
 * The Géoplateforme's data (IGN, France; open, no key): its WMTS and WMS rasters as raster layers; its WFS features as
 * GeoJSON are the services module's (`geoplateformeWfs`). Its basemaps, hillshade, terrain model and vector styles are
 * named options of the map (`'ign-plan'`, `hillshade`, `terrain: 'ign'`, `PLAN_STYLES`); the rasters credit the IGN by
 * themselves. Its services (geocoding, routes, altitudes) are those of the services module, declared in
 * `bindings/services`.
 */

import type { RasterOptions } from '../generated/cartography/raster.ts';
import { IGN_ATTRIBUTION } from '../generated/cartography/vectortiles/styles.ts';
import type { ExtrusionOptions } from '../generated/city/extrusions.ts';
import {
  geoplateformeGrid,
  geoplateformeMatrixSet,
  geoplateformeWmsTemplate,
  geoplateformeWmtsTemplate,
} from '../generated/map/module.ts';
import { geoplateformeWfs } from '../generated/services/services.ts';
import type { Style } from '../style/style.ts';
import type { GeoMapOptions } from '../types.ts';
import { defined } from '../util/defined.ts';

export { IGN_ATTRIBUTION };

/** France (metropolitan, Corsica included) in longitudes and latitudes, where the Géoplateforme's Lambert-93 layers
 * lie */
const FRANCE: [number, number, number, number] = [-5.5, 41, 10, 51.5];

/**
 * A layer of the Géoplateforme's WMTS as raster options for `addRaster`, crediting the IGN:
 * `geoplateformeWmts('ORTHOIMAGERY.ORTHOPHOTOS', { format: 'image/jpeg' })`. The layer names are those of its
 * capabilities (https://data.geopf.fr/wmts?SERVICE=WMTS&REQUEST=GetCapabilities). In its Web Mercator grid (`PM`) by
 * default, or one with some of its levels (`matrixSet: 'PM_0_18'`, its first and deepest the layer's `minZoom` and `maxZoom`); a Lambert-93
 * layer in its matrix set (`matrixSet: '2154_10cm_6_20'`, a set of 5 or 10 cm, read from the capabilities) or another
 * `grid` (from `wmtsGrid`, its set named) is reprojected by the map
 */
export const geoplateformeWmts = (
  layer: string,
  options: { format?: string; style?: string; matrixSet?: string } & Omit<RasterOptions, 'url'> = {},
): RasterOptions => {
  const { format = 'image/png', style = 'normal', matrixSet, ...raster } = options;
  const set = (typeof raster.grid === 'object' ? raster.grid.name : undefined) ?? matrixSet ?? 'PM';
  // Web Mercator, all its levels or some (`PM_0_18`: the layers of LiDAR HD), or Lambert-93
  const levels = geoplateformeMatrixSet(set);

  // A Lambert-93 set's levels, read in Rust (`isard_layers::xyz::geoplateforme::lambert93_grid`)
  const lambert93 = raster.grid === undefined && levels.lambert93 === 1 ? geoplateformeGrid(set) : undefined;

  if (lambert93) {
    raster.grid = lambert93;
  } else if (raster.grid === undefined && Number.isNaN(levels.deepest)) {
    throw new Error(
      `isard: the grid of the matrix set ${set}: wmtsGrid(capabilities, '${layer}', { matrixSet: '${set}' })`,
    );
  }

  return {
    ...(raster.grid === undefined ? { minZoom: levels.first, maxZoom: levels.deepest } : {}),
    attribution: IGN_ATTRIBUTION,
    ...defined(raster),
    url: geoplateformeWmtsTemplate(layer, format, style, set),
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

  return {
    maxZoom: 20,
    attribution: IGN_ATTRIBUTION,
    ...(projected ? { grid: { crs, matrices: [], ...(crs === 'EPSG:2154' ? { bounds: FRANCE } : {}) } } : {}),
    ...defined(raster),
    url: geoplateformeWmsTemplate(layers, format, styles, crs),
  };
};

/** The vector tiles of LiDAR HD's tiles, those cartes.gouv.fr shows (from zoom 10): a polygon each, its COPC file's URL */
const LIDAR_HD_TILES = 'https://data.geopf.fr/tms/1.0.0/IGNF_NUAGES-DE-POINTS-LIDAR-HD-produit';
const LIDAR_HD_TILES_LAYER = 'nuage_dalle';

/** The survey blocks of LiDAR HD as vector tiles (`nuage_bloc`, zoom 1 to 10), cartes.gouv.fr's at a smaller scale */
const LIDAR_HD_BLOCKS = 'https://data.geopf.fr/tms/1.0.0/IGNF_NUAGES-DE-POINTS-LIDAR-HD-chantier';

/**
 * The footprints of LiDAR HD, as cartes.gouv.fr shows them: MapLibre styles for `map.vectorTiles({ style })`, one for
 * each source (a style's tiles come from its first vector source). `blocks`: its survey blocks, outlined, filled over
 * the whole country (the fill fading out from zoom 8 to 11); `tiles`: its tiles of a square kilometre, outlined from
 * zoom 11 (its style layer's `minzoom`). Where the survey is, under its points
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

/** Options with their preset's under them: those left out, or undefined */
export const withPreset = <T extends Pick<GeoMapOptions, 'preset'>>(options: T): T =>
  options.preset ? { ...options, ...IGN_PRESETS[options.preset], ...defined(options) } : options;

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
