/** A coast within a mask: the coastal chart of the SHOM and the IGN at sea, the orthophotos on land, around Saint-Malo */
import { geoplateformeWfs, geoplateformeWmts, type RasterOptions } from 'isard';

/** The mouth of the Rance between Saint-Malo and Dinard, seen from above, north up */
export const CAMERA = { center: [-2.03, 48.63] as [number, number], zoom: 13.2, pitch: 0, bearing: 0 };

/** The communes of the coast, west, south, east, north: their outlines follow it */
export const BOX: [number, number, number, number] = [-2.2, 48.55, -1.85, 48.72];

/** The land: the communes of the coast (ADMIN EXPRESS) */
export const land = () => geoplateformeWfs('ADMINEXPRESS-COG.LATEST:commune', BOX);

/** The coastal chart, SHOM's marine charts assembled with the IGN's maps (not for navigation) */
export const CHART: RasterOptions = geoplateformeWmts('GEOGRAPHICALGRIDSYSTEMS.COASTALMAPS', {
  matrixSet: 'PM_6_16',
  minZoom: 6,
});

/** The altitudes of the Terrain Tiles of AWS (worldwide, Terrarium PNGs), transparent: read by a mask, not shown */
export const ALTITUDES: RasterOptions = {
  url: 'https://s3.amazonaws.com/elevation-tiles-prod/terrarium/{z}/{x}/{y}.png',
  maxZoom: 14,
  opacity: 0,
  attribution:
    '<a href="https://github.com/tilezen/joerd/blob/master/docs/attribution.md">Terrain Tiles</a> (Mapzen, AWS)',
};

/** The land by its altitudes, in metres: a metre above the mean sea level and up */
export const ABOVE_SEA: [min: number, max: number] = [1, 9000];
