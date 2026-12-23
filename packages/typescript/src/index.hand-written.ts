/**
 * The public names of the hand-written web host: the DOM's controls and overlays, the map and what is not declared in
 * Rust yet. The package's entry (`index.ts`, made by `bun run api`) exports them all beside the generated files'
 * names: a line leaves this file when its module becomes generated.
 */

export type { LineOfSight, SightPoint } from './analysis/sight.ts';
export { basicStyle } from './cartography/archive-layer.ts';
export { OPENFREEMAP_ATTRIBUTION } from './cartography/basemaps.ts';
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
  geoPackageOf,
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
export type { ImageOptions, Pixels, SpriteIcon } from './cartography/icons.ts';
export { type OgcSource, type OgcSourceOptions, ogcSource } from './cartography/ogcapi.ts';
export type { VectorFeature, VectorLayerStyle } from './cartography/vectors.ts';
export { isStreet } from './cartography/vectortiles/companions.ts';
export type { FurnitureOptions, LampsOptions, TreesOptions } from './cartography/vectortiles/models.ts';
export type { LoadedStyle } from './cartography/vectortiles/style.ts';
export type { LabelsOptions, VectorRasterOptions, VectorTilesOptions } from './cartography/vectortiles.ts';
export { OPENFREEMAP_STYLES, PLAN_STYLES, VectorTiles } from './cartography/vectortiles.ts';
export type { PolygonArrays, TileKey } from './city/extrusions.ts';
export { type TreeColors, type TreeKind, type TreeOptions, treeKind } from './city/trees.ts';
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
export { type ReadBytes, type SchemaEntry, SqliteFile, type SqlRow, type SqlValue } from './data/sqlite.ts';
export { parseGeoPackageGeometry, parseWkb } from './data/wkb.ts';
export { WEB_IFC } from './decoding/protocol.ts';
export { crsOfWkt } from './geodesy/wkt.ts';
export type { Panorama } from './imagery/panoramas.ts';
export { panoramaxStyle } from './imagery/panoramax.ts';
export type { QuadCorner, QuadCorners } from './imagery/scene-images.ts';
export type { CanvasFrame, CustomFrame, CustomLayerInterface } from './layers/custom.ts';
export { CustomLayer } from './layers/custom.ts';
export { Layer } from './layers/layers.ts';
export type { ShaderAttribute, ShaderLayerOptions } from './layers/shader.ts';
export { ShaderLayer } from './layers/shader.ts';
export type { Effect, EffectOptions } from './map/effect.ts';
export type { FollowedLayer, FollowedWfs } from './map/follow.ts';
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
export type { MapXRSession, XROptions, XRPlacement, XRSelectEvent } from './map/xr.ts';
export { GeoMap, type LayerSpec } from './map.ts';
export type { GroundOptions, GroundTexture, GroundUniform } from './relief/ground.ts';
export { GroundLayer } from './relief/ground.ts';
export { interpolate } from './style/feature-values.ts';
export type {
  Json,
  RasterSource,
  Style,
  StyleLayer,
} from './style/vectorstyle.ts';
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
  PhotoOptions,
  PickOptions,
  Placement,
  PngEncoding,
  Point,
  PolarProjection,
  Projection,
  Quality,
  RasterGrid,
  RasterMask,
  SunOptions,
  SwipeOptions,
  TerrainEncoding,
  TerrainFormat,
  TerrainMode,
  TerrainModel,
  TerrainOptions,
  TerrainSource,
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
export { ScaleControl, type ScaleOptions } from './ui/scale.ts';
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
