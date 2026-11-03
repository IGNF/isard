/** A relief of several sources over the Mont Blanc, on the border of France, Italy and Switzerland */
import type { TerrainOptions, TerrainSource } from 'isard';

/** A pit dug in the plain of the Arve at Le Fayet: 250 m down within its polygon */
export const PIT: TerrainSource = {
  height: 250,
  mode: 'subtract',
  mask: {
    type: 'Polygon',
    coordinates: [
      [
        [6.688, 45.906],
        [6.702, 45.905],
        [6.704, 45.912],
        [6.69, 45.913],
        [6.688, 45.906],
      ],
    ],
  },
};

/** The Mont Blanc from the north, over the Aiguille du Midi: Italy beyond the summit */
export const CAMERA = { center: [6.87, 45.85] as [number, number], zoom: 11.6, pitch: 64, bearing: 200 };

/** The pit close up, from the north-west: the relief's tiles are three levels coarser than the image, so it shows up
 * close */
const AT_PIT = { center: [6.696, 45.909] as [number, number], zoom: 14.2, pitch: 55, bearing: 135 };

/** The reliefs to compare, each with its view: the IGN's alone (France only, flat beyond), composed over the
 * worldwide Terrain Tiles, and a pit dug in that */
export const RELIEFS: { name: string; terrain: TerrainOptions; camera: typeof CAMERA }[] = [
  { name: 'IGN alone', terrain: { model: 'ign' }, camera: CAMERA },
  { name: 'Composed', terrain: { sources: [{ model: 'terrain-tiles' }, { model: 'ign' }] }, camera: CAMERA },
  { name: 'A pit dug', terrain: { sources: [{ model: 'terrain-tiles' }, { model: 'ign' }, PIT] }, camera: AT_PIT },
];

/** Sentinel-2 in true colors, 8 August 2025: a COG of both sides of the border */
export const SENTINEL =
  'https://sentinel-cogs.s3.us-west-2.amazonaws.com/sentinel-s2-l2a-cogs/31/T/GL/2025/8/S2A_31TGL_20250808_0_L2A/TCI.tif';

export const ATTRIBUTION = 'Copernicus Sentinel-2 data 2025 (ESA)';
