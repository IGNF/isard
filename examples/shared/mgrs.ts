/** The MGRS example's view and position, shared by its versions */

/** Paris and the east of Île-de-France: four 100 km squares of zone 31U, DQ and EQ either side of 3° E */
export const CAMERA = { center: [2.75, 48.78] as [number, number], zoom: 8.6 };

/** A position as a team gives it: the Eiffel Tower to the metre */
export const POSITION = '31U DQ 48252 11954';

/** Its longitude and latitude, for the versions without isard's functions at hand (React Native, Python): what
 * `fromMgrs(POSITION).lonLat` gives */
export const POSITION_LONLAT: [number, number] = [2.294507, 48.858396];

/** It written to 100 m, as `toMgrs(lonLat, 3)` gives it */
export const POSITION_LABEL = '31U DQ 482 119';
