/**
 * isard: a WebGPU map engine for large, interactive data layers, labels and 3D Tiles.
 *
 * ```ts
 * import { GeoMap } from 'isard';
 * import { Marker, NavigationControl, Popup } from 'isard/ui';
 * const map = await GeoMap.create(container, { center: [2.4246, 48.8457], zoom: 13 });
 * const network = map.addNetwork({ nodes, edges, max: 1800, contour: 300 });
 * map.on('hover', ({ lonLat }) => lonLat && network.setValues(travelTimes(lonLat)));
 * map.addTiles3d({ url: 'https://…/tileset.json' });
 * map.addControl(new NavigationControl());
 * new Marker().setLonLat([2.4246, 48.8457]).setPopup(new Popup({ offset: [0, -34] }).setText('Here')).addTo(map);
 * ```
 */

export type { LineOfSight } from './analysis/sight.ts';
export { basicStyle } from './cartography/archive-layer.ts';
export { type ArchiveDescription, archiveDescription } from './cartography/archives.ts';
export { OPENFREEMAP_ATTRIBUTION } from './cartography/basemaps.ts';
export type { CrsGrid, MgrsGrid } from './cartography/coordinate-grids.ts';
export {
  type GeoPackage,
  openGeoPackage,
} from './cartography/geopackage.ts';
export {
  type BdTopoBuilding,
  bdtopoBuildings,
  bdtopoRoofs,
  geoplateformeWms,
  geoplateformeWmts,
  IGN_ATTRIBUTION,
  IGN_PRESETS,
  type IgnPreset,
  LIDAR_HD_FOOTPRINTS,
} from './cartography/geoplateforme.ts';
export { DEFAULT_FONT, GLYPHS_URL } from './cartography/glyphs.ts';
export type { Pixels } from './cartography/icons.ts';
export { type OgcSource, type OgcSourceOptions, ogcSource } from './cartography/ogcapi.ts';
export type { VectorFeature, VectorLayerStyle } from './cartography/vectors.ts';
export { isStreet } from './cartography/vectortiles/companions.ts';
export type { LoadedStyle } from './cartography/vectortiles/style.ts';
export type { VectorTilesOptions } from './cartography/vectortiles.ts';
export { OPENFREEMAP_STYLES, PLAN_STYLES, VectorTiles } from './cartography/vectortiles.ts';
export type { PolygonArrays, TileKey } from './city/extrusions.ts';
export { treeKind } from './city/trees.ts';
export { circleRing, flightLevel, rangeRings, type VolumeStretch } from './city/volumes.ts';
export type {
  AttributeColumn,
  FeatureRows,
  GeoJsonRows,
  GeometryColumns,
  GeometryKind,
} from './data/columns.ts';
export { FeatureColumns } from './data/columns.ts';
export type {
  Expression,
  Feature,
  FeatureCollection,
  FeatureData,
  FeatureLayerRows,
  Filter,
  Geometry,
  Position,
  Properties,
  Ramp,
  Size,
  Stops,
  Styled,
} from './data/features.ts';
export { parseColor } from './data/features.ts';
export type { ShapefileParts } from './data/files.ts';
export type { GeoArrowTable } from './data/geoarrow.ts';
export { reproject } from './data/reproject.ts';
export { WEB_IFC } from './decoding/tasks.ts';
// The names of the generated files. The other lines export the code written by hand: a name also written in one of them
// wins over the generated one, without an error
export * from './generated/index.ts';
export type {
  NetworkStats,
  PickHit,
  PickResult,
  PointCloudInfo,
  PointCloudPoint,
  PointCloudStats,
  RasterLayerStats,
  Tiles3dStats,
} from './generated/wasm/isard_webgpu.js';
export type { LonLat } from './geodesy/lon-lat.ts';
export { crsOfWkt } from './geodesy/wkt.ts';
export type { Panorama } from './imagery/panoramas.ts';
export { panoramaxStyle } from './imagery/panoramax.ts';
export type { QuadCorner, QuadCorners } from './imagery/scene-images.ts';
export type { CanvasFrame, CustomFrame, CustomLayerInterface } from './layers/custom.ts';
export { CustomLayer } from './layers/custom.ts';
export { Layer } from './layers/layers.ts';
export type { Anchor } from './map/anchor.ts';
export { AttributionControl, type AttributionOptions } from './map/attribution-control.ts';
export { type Control, type ControlPosition, controlButton } from './map/control.ts';
export type { ControlSpec } from './map/described-controls.ts';
export { MapListeners } from './map/events.ts';
export type { FollowedLayer, FollowedWfs } from './map/follow.ts';
export type { HoverPicking } from './map/hover-pick.ts';
export type { InScene, SceneHost } from './map/in-scene.ts';
export type { HandWrittenLayerSpec } from './map/layer-descriptions.ts';
export type {
  DescribedLayer,
  FeatureType,
  LayerDescription,
  Loaded,
  LoadedLayerSpec,
  WithDataUrl,
} from './map/layer-spec.ts';
export type { Positioned } from './map/overlay-host.ts';
export { addStyle } from './map/style-sheet.ts';
export type { MapXRSession, XROptions, XRPlacement, XRSelectEvent } from './map/xr.ts';
export { GeoMap } from './map.ts';
export { prepareServices } from './services/module.ts';
export type {
  Json,
  RasterSource,
  Style,
  StyleLayer,
} from './style/style.ts';
export { interpolate } from './style/values.ts';
export type { Filled } from './types.ts';
export { type AllowedOriginsOptions, setAllowedOrigins, setRequestHeaders } from './util/requests.ts';
