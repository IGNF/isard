/**
 * isard: a WebGPU map engine (WebGL2 where a browser has no WebGPU) for large, interactive data layers, labels and
 * 3D Tiles.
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
export { OPENFREEMAP_ATTRIBUTION, TERRAIN_TILES_ATTRIBUTION } from './basemap/basemaps.ts';
export type { TileGrid, TileMatrix } from './basemap/grid.ts';
export { type Mbtiles, mbtiles, mbtilesOf } from './basemap/mbtiles.ts';
export { coniferModel, type TreeColors, treeModel } from './basemap/models/trees.ts';
export { type NitfOptions, nitfGrid } from './basemap/nitflayer.ts';
export {
  PMTiles,
  type PmtilesEntry,
  type PmtilesHeader,
  type PmtilesTileType,
  tileIdToZxy,
  zxyToTileId,
} from './basemap/pmtiles.ts';
export { basicStyle, type MbtilesOptions, type PmtilesOptions } from './basemap/pmtileslayer.ts';
export type { PngEncoding } from './basemap/terrain.ts';
export { parseTileMatrixSet } from './basemap/tms.ts';
export type {
  CandidateIcon,
  CandidateOverlap,
  Json,
  LabelCandidate,
  RasterSource,
  Style,
  StyleLayer,
} from './basemap/vectorstyle.ts';
export type { VectorExtrusionOptions } from './basemap/vectortiles/extrusions.ts';
export type { FurnitureOptions } from './basemap/vectortiles/furniture.ts';
export type { LabelsOptions } from './basemap/vectortiles/labels.ts';
export type { LampsOptions } from './basemap/vectortiles/lamps.ts';
export type { StreetWindLayer, StreetWindOptions } from './basemap/vectortiles/street-wind.ts';
export type { LoadedStyle } from './basemap/vectortiles/style.ts';
export type { TreesOptions } from './basemap/vectortiles/trees.ts';
export { isStreet, type VectorsOptions } from './basemap/vectortiles/vectors.ts';
export type { VectorRasterOptions, VectorTilesOptions } from './basemap/vectortiles.ts';
export { OPENFREEMAP_STYLES, PLAN_STYLES, VectorTiles } from './basemap/vectortiles.ts';
export { parseWmtsGrid, wmtsGrid } from './basemap/wmts.ts';
export { type ColladaImages, colladaImages, loadCollada, parseCollada } from './data/collada.ts';
export type {
  AttributeColumn,
  FeatureRows,
  GeoJsonRows,
  GeometryColumns,
  GeometryKind,
} from './data/columns.ts';
export { FeatureColumns } from './data/columns.ts';
export {
  type Crs,
  type CrsLike,
  getCrs,
  lambertConformalConic,
  polarStereographic,
  registerCrs,
  reproject,
  transverseMercator,
} from './data/crs.ts';
export { type CsvOptions, parseCsv, parseWktGeometry } from './data/csv.ts';
export type { GeoArrowTable } from './data/geoarrow.ts';
export {
  type GeoPackage,
  type GeoPackageContent,
  type GeoPackageOptions,
  geoPackageOf,
  openGeoPackage,
} from './data/geopackage.ts';
export { parseGpx } from './data/gpx.ts';
export {
  type IfcElement,
  type IfcModel,
  type IfcOptions,
  type IfcPlace,
  type IfcProperties,
  type IfcStorey,
  loadIfc,
  WEB_IFC,
} from './data/ifc.ts';
export { type KlvFrame, klvCamera, klvCameraAt, parseKlv } from './data/klv.ts';
export { parseKml } from './data/kml.ts';
export {
  fromMgrs,
  fromUtm,
  latitudeBand,
  type MgrsPosition,
  squareId,
  toMgrs,
  toUtm,
  type Utm,
  utmZone,
} from './data/mgrs.ts';
export {
  blockPixels,
  jpegBlock,
  type NitfCorner,
  type NitfFile,
  type NitfImage,
  parseNitf,
  type RpfFrame,
} from './data/nitf.ts';
export {
  type OgcFeaturesOptions,
  type OgcSource,
  type OgcTileset,
  type OgcTilesOptions,
  ogcFeatures,
  ogcMapTiles,
  ogcSource,
  ogcTiles,
} from './data/ogcapi.ts';
export { crsOfWkt } from './data/prj.ts';
export { loadShapefile, parseShapefile, type ShapefileOptions, type ShapefileParts } from './data/shapefile.ts';
export { type ReadBytes, type SchemaEntry, SqliteFile, type SqlRow, type SqlValue } from './data/sqlite.ts';
export { parseTopoJson, type TopoGeometry, type Topology } from './data/topojson.ts';
export { parseGeoPackageGeometry, parseWkb } from './data/wkb.ts';
export type { DecoderUrls } from './decoding/decoders.ts';
export {
  BATIMENTS_3D_URL,
  type BdTopoBuilding,
  batiments3d,
  bdtopoBuildings,
  bdtopoRoofs,
  type GeocodedPlace,
  geoplateformeGeocode,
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
} from './geoplateforme.ts';
export { type Grid, windAt, windFields } from './grids.ts';
export type { CanvasFrame, CustomFrame, CustomLayerInterface } from './layers/custom.ts';
export { CustomLayer } from './layers/custom.ts';
export type { ExtrusionOptions, ExtrusionStyle, PolygonArrays, TileKey } from './layers/extrusions.ts';
export { ExtrusionLayer } from './layers/extrusions.ts';
export type {
  CircleOptions,
  CircleStyle,
  Expression,
  Feature,
  FeatureCollection,
  FeatureData,
  FeatureLayerData,
  FeatureLayerRows,
  FeatureLayerStyle,
  FillOptions,
  FillStyle,
  Filter,
  Geometry,
  LineOptions,
  LineStyle,
  Position,
  Properties,
  Ramp,
  Size,
  Stops,
  Styled,
} from './layers/features.ts';
export { CircleLayer, FeatureLayer, FillLayer, interpolate, LineLayer, parseColor } from './layers/features.ts';
export type { FlowField, FlowOptions, FlowStyle, TimedField } from './layers/flow.ts';
export { FlowLayer, flowFieldFromImage, flowFieldsFromImage } from './layers/flow.ts';
export type { TextPart } from './layers/glyphs.ts';
export { DEFAULT_FONT, GLYPHS_URL } from './layers/glyphs.ts';
export type { GroundOptions, GroundTexture, GroundUniform } from './layers/ground.ts';
export { GroundLayer } from './layers/ground.ts';
export type { ImageOptions, Pixels, SpriteIcon } from './layers/icons.ts';
export { Layer } from './layers/layers.ts';
export type { ModelAnimation, ModelInstance, ModelOptions, ModelPath } from './layers/models.ts';
export { ModelLayer } from './layers/models.ts';
export { NetworkLayer } from './layers/network.ts';
export {
  type CalibratedPanoramaOptions,
  type Panorama,
  type PanoramaOptions,
  type PanoramaPhoto,
  Panoramas,
  type PhotoPanoramaOptions,
} from './layers/panoramas.ts';
export { type PhotoOptions, photoModel } from './layers/photos.ts';
export type {
  ClassStyle,
  PointCloudFile,
  PointCloudFiles,
  PointCloudOptions,
  PointCloudStyle,
  PointColor,
  VirtualPointCloud,
} from './layers/pointclouds.ts';
export { CLASSIFICATIONS, ELEVATION_RAMP, PointCloudLayer, vpcFiles } from './layers/pointclouds.ts';
export { RasterLayer } from './layers/raster.ts';
export type { ShaderAttribute, ShaderLayerOptions } from './layers/shader.ts';
export { ShaderLayer } from './layers/shader.ts';
export type { SplatsOptions } from './layers/splats.ts';
export type { Overlap, SymbolOptions, SymbolStyle } from './layers/symbols.ts';
export { SymbolLayer } from './layers/symbols.ts';
export { Tiles3dLayer } from './layers/tiles3d.ts';
export { type TreeKind, type TreeOptions, treeKind } from './layers/trees.ts';
export { type VectorFeature, VectorLayer, type VectorSublayer } from './layers/vectors.ts';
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
} from './layers/volumes.ts';
export type { CrsGrid, CrsGridLabel, CrsGridOptions } from './map/crs-grid.ts';
export type { MapDescription } from './map/description.ts';
export type { Effect, EffectOptions } from './map/effect.ts';
export type { FeatureDataLayer, FollowedWfs, FollowWfsOptions } from './map/follow-wfs.ts';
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
export type { MgrsGrid, MgrsGridLabel, MgrsGridOptions } from './map/mgrs-grid.ts';
export type { ProjectedImage, ProjectedImageOptions } from './map/projected-image.ts';
export type {
  LineOfSight,
  LineOfSightEnds,
  LineOfSightOptions,
  LineOfSightResult,
  SightPoint,
  SightProfilePoint,
} from './map/sight.ts';
export type {
  ProjectorCamera,
  QuadCorner,
  QuadCorners,
  Video,
  VideoOptions,
  VideoPlace,
} from './map/video.ts';
export type { MapXRSession, XROptions, XRPlacement, XRSelectEvent } from './map/xr.ts';
export { GeoMap, type LayerSpec } from './map.ts';
export {
  PANORAMAX_API,
  type PanoramaxPicture,
  type PanoramaxSequenceOptions,
  panoramaxPanoramas,
  panoramaxPhoto,
  panoramaxPicture,
  panoramaxSequence,
  panoramaxStyle,
} from './panoramax.ts';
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
export type { RoofMode } from './util/roofs.ts';
export { sunPosition } from './util/sun.ts';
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
