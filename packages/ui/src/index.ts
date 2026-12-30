/**
 * `isard/ui`: the widgets of a page around its map, the controls of its corners (zoom and compass, scale, search,
 * coordinates, minimap, time) and what stands at a position (markers, popups, panels). Written on `isard`'s public API
 * alone, as an application writes its own.
 */

export { CoordinatesControl, type CoordinatesOptions } from './coordinates.ts';
export { type ControlSpec, controlOf } from './described.ts';
export { MinimapControl, type MinimapOptions } from './minimap.ts';
export { NavigationControl, type NavigationOptions } from './navigation.ts';
export {
  Marker,
  type MarkerEvent,
  type MarkerEvents,
  type MarkerOptions,
  Panel,
  type PanelOptions,
  Popup,
  type PopupEvents,
  type PopupOptions,
} from './overlay.ts';
export { ScaleControl, type ScaleOptions } from './scale.ts';
export { SearchControl, type SearchOptions, typedCoordinates } from './search.ts';
export { TimeControl, type TimeControlOptions } from './time.ts';
