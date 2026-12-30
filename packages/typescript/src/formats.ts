/**
 * `isard/formats`: a `.prj`'s CRS (`crsOfWkt`) and a video's KLV metadata (`parseKlv`). The feature layers read their
 * files themselves: `map.addLines({ data: { url: 'track.gpx', format: 'gpx' } })` (GeoJSON, KML, GPX, CSV, TopoJSON,
 * Shapefile), the models layer its COLLADA and IFC models (`map.addModels({ url, format: 'collada' })`).
 */

export { type ArchiveDescription, archiveDescription } from './cartography/archives.ts';
export * from './generated/formats.ts';
export { crsOfWkt } from './geodesy/wkt.ts';
