/** Find a building's examples (TypeScript and React): the tallest buildings of the district from the BD TOPO's WFS,
 * each with its box from its ground to its roof in heights above the ellipsoid, the box `fitBounds` frames and
 * `refine` loads */

import { type FitBox, geoplateformeWfs, type LonLat } from 'isard';
import { DISTRICT, type Tall, tallestOf } from './tallest.ts';

/** A building found, with its box */
export interface Building extends Tall {
  box: FitBox;
}

/** The `count` tallest buildings of the district, tallest first: their BD TOPO altitudes (NGF-IGN69) raised by `geoid`
 * (the geoid's height at a position, `map.geoidHeight`) into heights above the ellipsoid */
export const tallest = async (count: number, geoid: (lonLat: LonLat) => number): Promise<Building[]> =>
  tallestOf(await geoplateformeWfs('BDTOPO_V3:batiment', DISTRICT), count).map((building) => {
    const [west, south, east, north] = building.bounds;
    const lift = geoid([(west + east) / 2, (south + north) / 2]);

    return { ...building, box: { bounds: building.bounds, bottom: building.ground + lift, top: building.roof + lift } };
  });
