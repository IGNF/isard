/**
 * `isard/projections`: coordinate reference systems (Lambert-93, the CC zones, UTM, or any proj4 converter), GeoJSON
 * reprojected into longitudes and latitudes, and the tile grids of rasters served in another projection.
 *
 * ```ts
 * import { reproject, wmtsGrid } from 'isard/projections';
 * map.addFills({ data: reproject(parcels, 'EPSG:2154') });
 * map.addRaster({ url, grid: await wmtsGrid(capabilitiesUrl, 'PLANIGNV2.L93', { matrixSet: '2154_10cm_6_20' }) });
 * ```
 */

export { reproject } from './data/reproject.ts';
export * from './generated/projections.ts';
