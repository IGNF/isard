/** A coast within a mask: the coastal chart of the SHOM and the IGN at sea, the orthophotos on land, around Saint-Malo */
import { geoplateformeWfs, geoplateformeWmts, type RasterOptions } from 'isard';

/** The mouth of the Rance between Saint-Malo and Dinard, from the north */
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
