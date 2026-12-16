/** `isard/geoplateforme`: the Géoplateforme's data (IGN, France), from the cartography trade, and its services */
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
  lambert93Grid,
} from './cartography/geoplateforme.ts';
export { BATIMENTS_3D_URL, batiments3d } from './city/tiles3d.api.ts';
export { lidarHd, lidarHdFiles } from './lidar/pointclouds.api.ts';
export {
  type GeocodedPlace,
  geoplateformeElevations,
  geoplateformeGeocode,
  geoplateformeIsochrone,
  geoplateformeReverseGeocode,
  geoplateformeRoute,
  geoplateformeWfs,
  type Isochrone,
  type Route,
} from './services/services.api.ts';
