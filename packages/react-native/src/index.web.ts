/** isard in React Native for Web: `<IsardMapView>` in an iframe, the same page and messages as the app's WebView */

export { type IsardObject, js, prop, ref } from './api.ts';
export type { IsardMapViewHandle, MapViewProps } from './bridge.ts';
export { DEFAULT_ISARD_URL, inScript, mapHtml, WORKER_SHIM } from './html.ts';
export { IsardMapView, type IsardMapViewProps } from './IsardMapView.web.tsx';
export type { MapCamera, MapClick, MapFeature, MapLayer, MapOptions } from './protocol.ts';
