/** Find a building's examples (TypeScript and React): the building at an address from the BD TOPO's WFS, with its box
 * from its ground to its roof in heights above the ellipsoid, the box `fitBounds` frames and `refine` loads */

import { type FitBox, geoplateformeWfs, type LonLat } from 'isard';
import { around, type Building, buildingsOf, nearest } from './buildings.ts';

/** A building found, with its box */
export interface Found extends Building {
  box: FitBox;
}

/** The building at an address (its point on the facade: the nearest within some metres), its BD TOPO altitudes
 * (NGF-IGN69) raised by `geoid` (the geoid's height there, `map.geoidHeight`) into heights above the ellipsoid;
 * undefined for none */
export const buildingAt = async (lonLat: LonLat, geoid: (lonLat: LonLat) => number): Promise<Found | undefined> => {
  const building = nearest(buildingsOf(await geoplateformeWfs('BDTOPO_V3:batiment', around(lonLat))), lonLat);

  if (!building) return undefined;

  const lift = geoid(lonLat);

  return { ...building, box: { bounds: building.bounds, bottom: building.ground + lift, top: building.roof + lift } };
};
