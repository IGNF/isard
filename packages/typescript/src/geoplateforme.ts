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
} from './cartography/geoplateforme.ts';
export * from './generated/geoplateforme.ts';
