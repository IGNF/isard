/** `isard/geoplateforme`: the Géoplateforme's data (IGN, France), from the cartography trade, and its services */
export {
  BATIMENTS_3D_URL,
  type BdTopoBuilding,
  batiments3d,
  bdtopoBuildings,
  bdtopoRoofs,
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
