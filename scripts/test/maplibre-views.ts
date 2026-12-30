/** The views `maplibre.ts` draws with MapLibre, and their cameras */

/** A view: its style (an OpenFreeMap style's name, or a URL), and its camera */
export interface View {
  style: string;
  center: [lon: number, lat: number];
  zoom: number;
  pitch?: number;
  bearing?: number;
}

/** The IGN's grey style (`ign-plan-grey-vector`) */
const IGN_GREY = 'https://data.geopf.fr/annexes/ressources/vectorTiles/styles/PLAN.IGN/gris.json';

/** The views compared: the visual cases whose labels come from a basemap, at their example's first camera
 * (`maplibre-views.test.ts` fails when an example has moved) */
export const VIEWS: Record<string, View> = {
  basic: { style: 'positron', center: [2.4358, 48.8427], zoom: 15 },
  vector: { style: 'positron', center: [1.909, 47.902], zoom: 13 },
  'ogc-grid': { style: 'positron', center: [6.962, 50.938], zoom: 15 },
  nitf: { style: 'positron', center: [6.643, 44.9], zoom: 13.4 },
  geojson: { style: 'positron', center: [2.39, 48.84], zoom: 10.6 },
  geopackage: { style: 'positron', center: [6.648, 44.9005], zoom: 14.2 },
  lambert93: { style: 'positron', center: [2.317, 48.8595], zoom: 13.2 },
  shapefile: { style: 'positron', center: [4.87, 45.79], zoom: 10.4 },
  mall: { style: 'positron', center: [2.2372, 48.8906], zoom: 17.3, pitch: 58, bearing: -20 },
  'camera-controls': { style: 'liberty', center: [2.3499, 48.853], zoom: 16.5, pitch: 50, bearing: -20 },
  'ortho-city': { style: 'liberty', center: [2.3376, 48.8606], zoom: 16.8, pitch: 55, bearing: 30 },
  trees: { style: 'liberty', center: [2.6615, 48.4045], zoom: 16.3, pitch: 72, bearing: 20 },
  'vector-3d': { style: 'liberty', center: [2.3376, 48.8606], zoom: 16.2, pitch: 65, bearing: 30 },
  'vector-night': { style: 'liberty', center: [2.3322, 48.8705], zoom: 16.4, pitch: 70, bearing: -20 },
  'wind-streets': { style: 'liberty', center: [2.3376, 48.8606], zoom: 16.4, pitch: 55, bearing: 30 },
  network: { style: IGN_GREY, center: [2.425, 48.846], zoom: 15 },
  buildings: { style: IGN_GREY, center: [2.4225, 48.8452], zoom: 16.4, pitch: 60, bearing: -25 },
  xr: { style: 'liberty', center: [2.3488, 48.8534], zoom: 16, pitch: 60, bearing: -20 },
};
