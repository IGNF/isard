/** Airspace volumes over Grenoble (TypeScript, React, web component and React Native): areas made up for the example,
 * not the published airspace, between their floors and ceilings over the relief or the sea; a radar's range rings; a
 * flight crossing them */
import type { FeatureCollection } from 'isard';

/** Over Grenoble from the south-east: the restricted area before, the terminal area beyond, the Grésivaudan on the right */
export const CAMERA = { center: [5.58, 45.24] as [number, number], zoom: 9.1, pitch: 62, bearing: -55 };

/** What a volume carries: its name, its floor and ceiling (metres) and what each is above, its color */
export interface Airspace {
  name: string;
  floor: number;
  floorReference: 'ground' | 'sea';
  ceiling: number;
  ceilingReference: 'ground' | 'sea';
  color: string;
}

/** FL 115 in metres above the sea (as `flightLevel(115)`) */
const FL115 = 115 * 30.48;

/** The volumes: a control zone from the ground, a terminal area over it up to FL 115, a restricted area round a summit
 * (a point and its `radius`), a low-flying corridor up the Grésivaudan (a line and its `width`), 150 to 600 m above
 * the ground */
export const AIRSPACE: FeatureCollection<Airspace> = {
  type: 'FeatureCollection',
  features: [
    {
      type: 'Feature',
      properties: {
        name: 'CTR',
        floor: 0,
        floorReference: 'ground',
        ceiling: 1500,
        ceilingReference: 'sea',
        color: '#1c7ed6',
      },
      geometry: {
        type: 'Polygon',
        coordinates: [
          [
            [5.18, 45.28],
            [5.33, 45.44],
            [5.52, 45.42],
            [5.6, 45.27],
            [5.44, 45.16],
            [5.25, 45.18],
            [5.18, 45.28],
          ],
        ],
      },
    },
    {
      type: 'Feature',
      properties: {
        name: 'TMA',
        floor: 1500,
        floorReference: 'sea',
        ceiling: FL115,
        ceilingReference: 'sea',
        color: '#74c0fc',
      },
      geometry: {
        type: 'Polygon',
        coordinates: [
          [
            [5.08, 45.2],
            [5.22, 45.55],
            [5.68, 45.52],
            [5.74, 45.22],
            [5.42, 45.05],
            [5.08, 45.2],
          ],
        ],
      },
    },
    {
      type: 'Feature',
      properties: {
        name: 'R 12',
        floor: 0,
        floorReference: 'ground',
        ceiling: 3300,
        ceilingReference: 'sea',
        color: '#e03131',
      },
      geometry: { type: 'Point', coordinates: [5.904, 45.1261] },
    },
    {
      type: 'Feature',
      properties: {
        name: 'Corridor',
        floor: 150,
        floorReference: 'ground',
        ceiling: 600,
        ceilingReference: 'ground',
        color: '#f08c00',
      },
      geometry: {
        type: 'LineString',
        coordinates: [
          [5.73, 45.2],
          [5.86, 45.26],
          [5.98, 45.36],
          [6.15, 45.47],
        ],
      },
    },
  ],
};

/** The restricted area's radius, the corridor's width (metres) */
export const RADIUS = 6000;
export const WIDTH = 3000;
/** Translucent: the relief seen through them */
export const OPACITY = 0.35;

/** A radar's range rings, on the Croix de Chamrousse: every 10 km to 30 */
export const RADAR: [number, number] = [5.904, 45.1261];
export const RADII = [10_000, 20_000, 30_000];

/** A flight from the west to Grenoble then up the valley, its altitudes above the sea (metres): through the terminal
 * area, then the restricted one */
export const FLIGHT: [number, number, number][] = [
  [4.95, 45.3, 3600],
  [5.25, 45.3, 3000],
  [5.5, 45.26, 2400],
  [5.72, 45.2, 1800],
  [5.85, 45.15, 2600],
  [6.05, 45.1, 3200],
];
export const FLIGHT_LINE = {
  type: 'FeatureCollection' as const,
  features: [
    { type: 'Feature' as const, properties: {}, geometry: { type: 'LineString' as const, coordinates: FLIGHT } },
  ],
};

/** The volumes' style: their own floors, ceilings and colors */
export const VOLUME_STYLE = {
  color: (p: Airspace) => p.color,
  floor: (p: Airspace) => p.floor,
  floorReference: (p: Airspace) => p.floorReference,
  ceiling: (p: Airspace) => p.ceiling,
  ceilingReference: (p: Airspace) => p.ceilingReference,
  radius: RADIUS,
  width: WIDTH,
  opacity: OPACITY,
};

/** A volume's line in the panel: its name, its floor and ceiling */
export const describe = (p: Airspace): string => {
  const height = (metres: number, reference: 'ground' | 'sea') =>
    metres === 0 && reference === 'ground'
      ? 'SFC'
      : `${Math.round(metres)} m ${reference === 'ground' ? 'AGL' : 'AMSL'}`;

  return `${p.name}: ${height(p.floor, p.floorReference)} – ${height(p.ceiling, p.ceilingReference)}`;
};

/** The labels' style: dark on a white halo */
export const LABEL = { size: 13, color: '#1f2933', haloColor: '#fff', haloWidth: 2, overlap: true };
