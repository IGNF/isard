/** `isard/react`'s hand-written part: the root, its context and hooks, the markers, popups, panels and controls, the
 * layers and values whose components are not generated yet; `react/index.ts` exports it with the generated components
 * (`react/components.api.tsx`) */

export type { Layer as LayerHandle } from '../layers/layers.ts';
export type { GeoMap, LayerSpec } from '../map.ts';
export type { LonLat } from '../types.ts';
export type { Marker as MarkerHandle, Panel as PanelHandle, Popup as PopupHandle } from '../ui/overlay.ts';
export type { Camera } from '../wasm/isard_webgpu.js';
export { Control, type ControlProps } from './Control.tsx';
export { CustomLayer, type CustomLayerProps } from './CustomLayer.tsx';
export { useMap, useMapEvent, useMapRedraw } from './context.ts';
export { Effect, type EffectProps } from './Effect.tsx';
export { useFrame } from './frame.ts';
export { IsardMap, type IsardMapProps, type MapEventProps } from './IsardMap.tsx';
export { Layer, type LayerProps, type LayerType } from './Layer.tsx';
export { Marker, type MarkerProps } from './Marker.tsx';
export { Panel, type PanelProps } from './Panel.tsx';
export { Popup, type PopupProps } from './Popup.tsx';
export { Panoramas, type PanoramasProps, Photo, type PhotoProps } from './Street.tsx';
export { Swipe, SwipeOther, type SwipeProps } from './Swipe.tsx';
export {
  geojson,
  gpx,
  ogcFeatures,
  type Source,
  shapefile,
  source,
  useLoaded,
  useLoadedEvent,
  useSource,
  wfs,
  windGrids,
} from './sources.ts';
export { Geometry, type GeometryProps, VectorGeometry, type VectorGeometryProps } from './VectorGeometry.tsx';
export {
  Furniture,
  Labels,
  Lamps,
  Raster,
  Trees,
  useVectorTiles,
  VectorTiles,
  type VectorTilesProps,
} from './VectorTiles.tsx';
export { Viewshed } from './Viewshed.tsx';
