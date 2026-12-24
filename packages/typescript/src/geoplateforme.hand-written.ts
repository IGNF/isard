/** The hand-written part of `isard/geoplateforme` (the entry itself, `geoplateforme.ts`, is made by `bun run api`):
 * the Géoplateforme's data of the cartography trade */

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
