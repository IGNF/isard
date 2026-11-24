/** The OGC API examples' services: public OGC API - Features and OGC API - Tiles (CORS open) */

import type { OgcSource, Style } from 'isard';

/** North Rhine-Westphalia's cadastre as OGC APIs (`ogc-api.nrw.de`, Geobasis NRW, open data): features (Parts 1 to
 * 3) and vector tiles */
export const NRW_CADASTRE = 'https://ogc-api.nrw.de/lika/v1';

/** Its administrative units: the Land, its districts, its municipalities (`art`, `name`, `ueboname` the unit above) */
export const COLLECTION = 'verwaltungseinheit';

/** Districts of North Rhine-Westphalia: each one's municipalities asked for by a CQL2 filter */
export const DISTRICTS = [
  'Hochsauerlandkreis',
  'Lippe',
  'Steinfurt',
  'Rhein-Sieg-Kreis',
  'Kleve',
  'Städteregion Aachen',
];

/** The CQL2 filter (Part 3) of a district's municipalities */
export const municipalitiesOf = (district: string) => `art = 'Gemeinde' AND ueboname = '${district}'`;

/** Where the features example looks: North Rhine-Westphalia whole */
export const NRW = { center: [7.6, 51.35] as [number, number], zoom: 7 };

/** The municipalities' color */
export const MUNICIPALITY_COLOR = '#2f6f8f';

/** The cadastre's land use as vector tilesets (their tiles' layer `nutzung`, the use in `nutzart`), the one in another
 * grid than Web Mercator taken by `tileMatrixSet`: `AdV_25832`, the German surveys' tiling in ETRS89 / UTM zone 32N
 * (EPSG:25832) */
export const LAND_USE_TILESETS = `${NRW_CADASTRE}/collections/nutzung/tiles`;
export const LAND_USE_GRID = 'AdV_25832';

/** The land use's colors, by its `nutzart`; others grey */
const USES: [use: string, color: string][] = [
  ['Wohnbaufläche', '#ecc9a4'],
  ['Fläche gemischter Nutzung', '#e3b48c'],
  ['Industrie- und Gewerbefläche', '#c9a9cc'],
  ['Fläche besonderer funktionaler Prägung', '#dba3a3'],
  ['Sport-, Freizeit- und Erholungsfläche', '#b5d99c'],
  ['Friedhof', '#a3c696'],
  ['Wald', '#7cae76'],
  ['Gehölz', '#95bf8b'],
  ['Landwirtschaft', '#efe9b3'],
  ['Fließgewässer', '#94c1e6'],
  ['Stehendes Gewässer', '#94c1e6'],
  ['Hafenbecken', '#94c1e6'],
  ['Straßenverkehr', '#ffffff'],
  ['Weg', '#f6f3ec'],
  ['Platz', '#f1ede5'],
  ['Bahnverkehr', '#cbc6be'],
];

/** The land use's layers: filled by its use, outlined */
export const LAND_USE_LAYERS: Style['layers'] = [
  {
    id: 'uses',
    type: 'fill',
    source: 'cadastre',
    'source-layer': 'nutzung',
    paint: { 'fill-color': ['match', ['get', 'nutzart'], ...USES.flat(), '#dddddd'] },
  },
  {
    id: 'parcels',
    type: 'line',
    source: 'cadastre',
    'source-layer': 'nutzung',
    paint: { 'line-color': '#8c7f73', 'line-width': 0.5 },
  },
];

/** The land use's style from a tileset */
export const landUseStyle = (cadastre: OgcSource): Style => ({
  version: 8,
  sources: { cadastre },
  layers: LAND_USE_LAYERS,
});

/** Where the tiles example looks: Cologne's centre, the cathedral and the Rhine */
export const COLOGNE = { center: [6.962, 50.938] as [number, number], zoom: 15 };

/** The credit of the cadastre's data (licence dl-de/zero-2-0) */
export const NRW_CREDIT = 'Cadastre: Geobasis NRW, Bezirksregierung Köln (dl-de/zero-2-0)';

/** CubeWerx's demonstration of OGC API - Tiles over Daraa (Syria), the OGC's testbed data: a mosaic of images as a
 * map tileset, the roads as a vector tileset (their tiles' layer `TransportationGroundCrv`); each a list of tilesets,
 * its Web Mercator one taken */
export const DARAA = 'https://test.cubewerx.com/cubewerx/cubeserv/demo/ogcapi/Daraa';
export const MOSAIC_TILES = `${DARAA}/collections/Daraa_mosaic_2019/map/tiles`;
export const ROAD_TILES = `${DARAA}/collections/TransportationGroundCrv/tiles`;
/** Their credit */
export const DARAA_CREDIT = 'Daraa: OGC testbed data, CubeWerx';
