/** Elevations from a DTED cell (TypeScript, React, web component and React Native): the Mont Blanc's degree */
import type { FeatureCollection, TerrainOptions } from 'isard';

/** The degree of the Mont Blanc, 6° to 7° E and 45° to 46° N, as a DTED level 1 cell (1201 × 1201 posts 3″ apart),
 * made from the Copernicus DEM GLO-30 */
export const DTED = 'https://cdn.jsdelivr.net/gh/graffkevin/isard-data@v8/dted/n45e006.dt1';

/** The credits the Copernicus DEM asks for */
export const COPERNICUS = 'Copernicus DEM GLO-30 © DLR e.V. 2010-2014, Airbus 2014-2018, Copernicus';

/** The cell's heights over the worldwide Terrain Tiles: they take over within its degree */
export const TERRAIN: TerrainOptions = {
  sources: [{ model: 'terrain-tiles' }, { url: DTED, attribution: COPERNICUS }],
};

/** The summit, named: where the cell's highest posts are */
export const SUMMIT: FeatureCollection<{ name: string }> = {
  type: 'FeatureCollection',
  features: [
    {
      type: 'Feature',
      properties: { name: 'Mont Blanc' },
      geometry: { type: 'Point', coordinates: [6.8652, 45.8326] },
    },
  ],
};
export const LABEL = { size: 14, color: '#1f2933', haloColor: '#fff', haloWidth: 2 };

/** The Mont Blanc from the north-west, over Chamonix */
export const CAMERA = { center: [6.87, 45.86] as [number, number], zoom: 11.4, pitch: 66, bearing: 150 };
