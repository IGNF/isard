/**
 * isard: a WebGPU map engine for large, interactive data layers, labels and 3D Tiles.
 *
 * ```ts
 * import { GeoMap } from 'isard';
 * const map = await GeoMap.create(container, { center: [2.4246, 48.8457], zoom: 13 });
 * const network = map.addNetwork({ nodes, edges, max: 1800, contour: 300 });
 * map.on('hover', ({ lonLat }) => lonLat && network.setValues(travelTimes(lonLat)));
 * map.addTiles3d({ url: 'https://…/tileset.json' });
 * map.addControl(new NavigationControl());
 * new Marker().setLonLat([2.4246, 48.8457]).setPopup(new Popup({ offset: [0, -34] }).setText('Here')).addTo(map);
 * ```
 */

export type {
  LineOfSight,
  LineOfSightEnds,
  LineOfSightOptions,
  LineOfSightResult,
  SightPoint,
  SightProfilePoint,
} from './analysis/sight.ts';
export { OPENFREEMAP_ATTRIBUTION, TERRAIN_TILES_ATTRIBUTION } from './cartography/basemaps.ts';
export type {
  CrsGrid,
  CrsGridLabel,
  CrsGridOptions,
  MgrsGrid,
  MgrsGridLabel,
  MgrsGridOptions,
} from './cartography/coordinate-grids.ts';
export {
  type GeoPackage,
  type GeoPackageContent,
  type GeoPackageOptions,
  geoPackageOf,
  openGeoPackage,
} from './cartography/geopackage.ts';
export {
  BATIMENTS_3D_URL,
  type BdTopoBuilding,
  batiments3d,
  bdtopoBuildings,
  bdtopoRoofs,
  geoplateformeWfs,
  geoplateformeWms,
  geoplateformeWmts,
  IGN_ATTRIBUTION,
  IGN_PRESETS,
  type IgnPreset,
  LIDAR_HD_FOOTPRINTS,
  lambert93Grid,
  lidarHd,
  lidarHdFiles,
} from './cartography/geoplateforme.ts';
export type { TextPart } from './cartography/glyphs.ts';
export { DEFAULT_FONT, GLYPHS_URL } from './cartography/glyphs.ts';
export type { TileGrid, TileMatrix } from './cartography/grid.ts';
export type { ImageOptions, Pixels, SpriteIcon } from './cartography/icons.ts';
export { type Mbtiles, mbtiles, mbtilesOf } from './cartography/mbtiles.ts';
export {
  blockPixels,
  jpegBlock,
  type NitfCorner,
  type NitfFile,
  type NitfImage,
  parseNitf,
  type RpfFrame,
} from './cartography/nitf.ts';
export { type NitfOptions, nitfGrid } from './cartography/nitflayer.ts';
export {
  type OgcFeaturesOptions,
  type OgcSource,
  type OgcTileset,
  type OgcTilesOptions,
  ogcFeatures,
  ogcMapTiles,
  ogcSource,
  ogcTiles,
} from './cartography/ogcapi.ts';
export {
  PMTiles,
  type PmtilesEntry,
  type PmtilesHeader,
  type PmtilesTileType,
  tileIdToZxy,
  zxyToTileId,
} from './cartography/pmtiles.ts';
export { basicStyle, type MbtilesOptions, type PmtilesOptions } from './cartography/pmtileslayer.ts';
export { RasterLayer } from './cartography/raster.ts';
export type { Overlap, SymbolOptions, SymbolStyle } from './cartography/symbols.ts';
export { SymbolLayer } from './cartography/symbols.ts';
export { parseTileMatrixSet } from './cartography/tms.ts';
export { VectorLayer, type VectorsOptions } from './cartography/vectors.api.ts';
export type { VectorFeature, VectorLayerStyle } from './cartography/vectors.ts';
export { isStreet } from './cartography/vectortiles/companions.ts';
export type { VectorExtrusionOptions } from './cartography/vectortiles/extrusions.ts';
export type { FurnitureOptions } from './cartography/vectortiles/furniture.ts';
export type { LabelsOptions } from './cartography/vectortiles/labels.ts';
export type { LampsOptions } from './cartography/vectortiles/lamps.ts';
export type { StreetWindLayer, StreetWindOptions } from './cartography/vectortiles/street-wind.ts';
export type { LoadedStyle } from './cartography/vectortiles/style.ts';
export type { TreesOptions } from './cartography/vectortiles/trees.ts';
export type { VectorRasterOptions, VectorTilesOptions } from './cartography/vectortiles.ts';
export { OPENFREEMAP_STYLES, PLAN_STYLES, VectorTiles } from './cartography/vectortiles.ts';
export { parseWmtsGrid, wmtsGrid, wmtsGridOf } from './cartography/wmts.ts';
export type { ExtrusionOptions, ExtrusionStyle, PolygonArrays, TileKey } from './city/extrusions.ts';
export { ExtrusionLayer } from './city/extrusions.ts';
export { coniferModel, type TreeColors, treeModel } from './city/meshes/trees.ts';
export type { ModelOptions } from './city/models.api.ts';
export { ModelLayer } from './city/models.api.ts';
export type { RoofMode } from './city/roofs.ts';
export { Tiles3dLayer } from './city/tiles3d.ts';
export { type TreeKind, type TreeOptions, treeKind } from './city/trees.ts';
export {
  type AltitudeReference,
  circleRing,
  flightLevel,
  rangeRings,
  VolumeLayer,
  type VolumeOptions,
  type VolumeStretch,
  type VolumeStyle,
  volumeShapes,
} from './city/volumes.ts';
export type {
  AttributeColumn,
  FeatureRows,
  GeoJsonRows,
  GeometryColumns,
  GeometryKind,
} from './data/columns.ts';
export { FeatureColumns } from './data/columns.ts';
export { type CsvOptions, parseCsv, parseWktGeometry } from './data/csv.ts';
export {
  CircleLayer,
  type CircleOptions,
  type CircleStyle,
  type FeatureLayerSpec,
  type FeatureLayerStyle,
  FillLayer,
  type FillOptions,
  type FillStyle,
  LineLayer,
  type LineOptions,
  type LineStyle,
} from './data/features.api.ts';
export type {
  Expression,
  Feature,
  FeatureCollection,
  FeatureData,
  FeatureLayerData,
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
export { FeatureLayer, interpolate, parseColor } from './data/features.ts';
export type { FeatureDataLayer, FollowedWfs, FollowWfsOptions } from './data/follow-wfs.ts';
export type { GeoArrowTable } from './data/geoarrow.ts';
export { parseGpx } from './data/gpx.ts';
export { parseKml } from './data/kml.ts';
export { reproject } from './data/reproject.ts';
export { loadShapefile, parseShapefile, type ShapefileOptions, type ShapefileParts } from './data/shapefile.ts';
export { type ReadBytes, type SchemaEntry, SqliteFile, type SqlRow, type SqlValue } from './data/sqlite.ts';
export { parseTopoJson, type TopoGeometry, type Topology } from './data/topojson.ts';
export { parseGeoPackageGeometry, parseWkb } from './data/wkb.ts';
export { WEB_IFC } from './decoding/protocol.ts';
export {
  type ApplicationCrs,
  Crs,
  type CrsLike,
  fromMgrs,
  fromUtm,
  getCrs,
  type LambertConformalConicParameters,
  lambertConformalConic,
  latitudeBand,
  type MgrsPosition,
  type PolarStereographicParameters,
  polarStereographic,
  registerCrs,
  squareId,
  type TransverseMercatorParameters,
  toMgrs,
  toUtm,
  transverseMercator,
  type Utm,
  utmZone,
} from './geodesy/geodesy.api.ts';
export { crsOfWkt } from './geodesy/wkt.ts';
export { type KlvFrame, klvCamera, klvCameraAt, parseKlv } from './imagery/klv.ts';
export {
  type CalibratedPanoramaOptions,
  type Panorama,
  type PanoramaOptions,
  type PanoramaPhoto,
  Panoramas,
  type PhotoPanoramaOptions,
} from './imagery/panoramas.ts';
export {
  PANORAMAX_API,
  type PanoramaxPicture,
  type PanoramaxSequenceOptions,
  panoramaxPanoramas,
  panoramaxPhoto,
  panoramaxPicture,
  panoramaxSequence,
  panoramaxStyle,
} from './imagery/panoramax.ts';
export { type PhotoOptions, photoModel } from './imagery/photos.ts';
export type { ProjectedImage, ProjectedImageOptions } from './imagery/projected-image.ts';
export type {
  ProjectorCamera,
  QuadCorner,
  QuadCorners,
  Video,
  VideoOptions,
  VideoPlace,
} from './imagery/video.ts';
export type { CanvasFrame, CustomFrame, CustomLayerInterface } from './layers/custom.ts';
export { CustomLayer } from './layers/custom.ts';
export { Layer } from './layers/layers.ts';
export type { ShaderAttribute, ShaderLayerOptions } from './layers/shader.ts';
export { ShaderLayer } from './layers/shader.ts';
export type {
  ClassStyle,
  PointCloudFile,
  PointCloudFiles,
  PointCloudFilesSource,
  PointCloudOptions,
  PointCloudStyle,
  PointColor,
  VirtualPointCloud,
} from './lidar/pointclouds.ts';
export { CLASSIFICATIONS, ELEVATION_RAMP, PointCloudLayer, vpcFiles } from './lidar/pointclouds.ts';
export type { SplatsOptions } from './lidar/splats.ts';
export type { Effect, EffectOptions } from './map/effect.ts';
export type { HoverPicking } from './map/hover-pick.ts';
export type { InScene, SceneHost } from './map/in-scene.ts';
export type {
  DescribedLayer,
  FeatureType,
  LayerDescription,
  Loaded,
  LoadedLayerSpec,
  WithDataUrl,
} from './map/layer-spec.ts';
export { type SunPosition, sunPosition } from './map/module.api.ts';
export type { MapXRSession, XROptions, XRPlacement, XRSelectEvent } from './map/xr.ts';
export { GeoMap, type LayerSpec } from './map.ts';
export { NetworkLayer } from './networks/network.ts';
export type { GroundOptions, GroundTexture, GroundUniform } from './relief/ground.ts';
export { GroundLayer } from './relief/ground.ts';
export type { PngEncoding } from './relief/terrain.ts';
export {
  type GeocodedPlace,
  geoplateformeElevations,
  geoplateformeGeocode,
  geoplateformeIsochrone,
  geoplateformeReverseGeocode,
  geoplateformeRoute,
  type Isochrone,
  type IsochroneCost,
  type IsochroneDirection,
  type OgcCollection,
  ogcCollections,
  type PlaceKind,
  parseWmtsCapabilities,
  type Route,
  type RouteOptimization,
  type TravelProfile,
  type WmtsCapabilities,
  type WmtsLayer,
  type WmtsMatrix,
  type WmtsMatrixLimits,
  type WmtsMatrixSet,
  type WmtsMatrixSetLink,
  wmtsCapabilities,
} from './services/services.api.ts';
export type {
  CandidateIcon,
  CandidateOverlap,
  Json,
  LabelCandidate,
  RasterSource,
  Style,
  StyleLayer,
} from './style/vectorstyle.ts';
export type {
  IfcElement,
  IfcPlace,
  IfcStorey,
  IfcSummary,
  MapDescription,
  ModelAnimation,
  ModelGlow,
  ModelHighlight,
  ModelInstance,
  ModelPath,
  ModelPosition,
} from './types.api.ts';
export type {
  AnimationOptions,
  AtmosphereOptions,
  Basemap,
  BasemapName,
  BodyOptions,
  CelestialBody,
  ClipBox,
  ClipCylinder,
  ClipPolygon,
  ClipVolume,
  ClockOptions,
  Collisions,
  ConicProjection,
  Drape,
  FeatureColor,
  FeatureHit,
  FeatureTime,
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
  MapHoverFeatureEvent,
  MapMemory,
  MapPointerEvent,
  MapReport,
  MapReportCause,
  MapReportHost,
  MapReportLayer,
  MapReportLimit,
  MapReportOptions,
  MapReportSpread,
  NetworkOptions,
  NetworkStyle,
  PickOptions,
  Placement,
  Point,
  PolarProjection,
  Projection,
  Quality,
  RasterGrid,
  RasterMask,
  RasterOptions,
  RasterStyle,
  RasterTime,
  SunOptions,
  SwipeOptions,
  TerrainEncoding,
  TerrainFormat,
  TerrainMode,
  TerrainModel,
  TerrainOptions,
  TerrainSource,
  Tiles3dOptions,
  Tiles3dStyle,
  TransverseProjection,
  ViewshedOptions,
} from './types.ts';
export { type ControlSpec, controlOf } from './ui/control-spec.ts';
export {
  AttributionControl,
  type AttributionOptions,
  type Control,
  type ControlPosition,
  NavigationControl,
  type NavigationOptions,
} from './ui/controls.ts';
export { CoordinatesControl, type CoordinatesOptions } from './ui/coordinates.ts';
export { MinimapControl, type MinimapOptions } from './ui/minimap.ts';
export {
  type Anchor,
  Marker,
  type MarkerEvent,
  type MarkerEvents,
  type MarkerOptions,
  Panel,
  type PanelOptions,
  Popup,
  type PopupEvents,
  type PopupOptions,
} from './ui/overlay.ts';
export { lengthLabel, roundLength, ScaleControl, type ScaleOptions } from './ui/scale.ts';
export { SearchControl, type SearchOptions, typedCoordinates } from './ui/search.ts';
export { TimeControl, type TimeControlOptions } from './ui/time.ts';
export { type AllowedOriginsOptions, setAllowedOrigins, setRequestHeaders } from './util/requests.ts';
export type {
  Camera,
  NetworkStats,
  PickHit,
  PickResult,
  PointCloudInfo,
  PointCloudPoint,
  PointCloudStats,
  RasterLayerStats,
  Tiles3dStats,
} from './wasm/isard_webgpu.js';
export type { FlowField, FlowOptions, FlowStyle, TimedField } from './weather/flow.ts';
export { FlowLayer, flowFieldFromImage, flowFieldsFromImage } from './weather/flow.ts';
export { type Grid, windAt, windFields } from './weather/grids.ts';
