/** isard in React Native: `<IsardMapView>`, the map in a WebView driven by its props and its ref */

export { type IsardObject, js, prop, ref } from './api.ts';
export type { IsardMapViewHandle, MapViewProps } from './bridge.ts';
export { DEFAULT_ISARD_URL, inScript, mapHtml, WORKER_SHIM } from './html.ts';
export { IsardMapView, type IsardMapViewProps } from './IsardMapView.tsx';
export type { MapCamera, MapClick, MapFeature, MapLayer, MapOptions } from './protocol.ts';
