/** A GeoPackage of Briançon (TypeScript, React, web component and React Native): PLAN IGN in its Lambert-93 tile grid,
 * the forts as features in Lambert-93 */

/** The file: its SQLite pages read by range requests as the map needs them */
export const GPKG = 'https://cdn.jsdelivr.net/gh/graffkevin/isard-data@v10/gpkg/briancon.gpkg';
/** Its feature table */
export const FORTS = 'forts';
export const IGN = '© IGN';

/** Over Briançon and its forts */
export const CAMERA = { center: [6.648, 44.9005] as [number, number], zoom: 14.2, pitch: 0, bearing: 0 };

/** The forts' style: the Cité Vauban filled, the forts as discs, their names */
export const OUTLINE = { color: '#8a1c1c', width: 2.5 };
export const FILL = { color: '#c0392b', opacity: 0.25 };
export const DISC = { color: '#c0392b', radius: 6, strokeColor: '#fff', strokeWidth: 2 };
export const LABEL = {
  size: 13,
  color: '#5c1010',
  haloColor: '#fff',
  haloWidth: 2,
  anchor: 'top' as const,
  offset: [0, 0.8] as [number, number],
};
