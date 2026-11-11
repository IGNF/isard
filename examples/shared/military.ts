/** A tactical situation in Champagne (TypeScript, React, web component and React Native), made up for the example:
 * friendly and hostile units, a brigade boundary, a phase line, the axes of the main and supporting attacks, an
 * objective and a planned assembly area. Their codes in both forms: MIL-STD-2525C's letters and the 20 digits of
 * 2525D and APP-6D */
import type { FeatureCollection } from 'isard';

/** Over the plain from the south */
export const CAMERA = { center: [4.35, 49.11] as [number, number], zoom: 10.2, pitch: 35, bearing: 0 };

/** A unit: its code and its designation */
export interface Unit {
  sidc: string;
  name: string;
}

const unit = (sidc: string, name: string, coordinates: [number, number]) => ({
  type: 'Feature' as const,
  properties: { sidc, name },
  geometry: { type: 'Point' as const, coordinates },
});

export const UNITS: FeatureCollection<Unit> = {
  type: 'FeatureCollection',
  features: [
    // Friendly: an infantry company (2525D), an armoured battalion (2525C), an artillery battery (2525D), a motorized
    // infantry company (2525C)
    unit('10031000151211000000', 'A/1', [4.255, 49.06]),
    unit('SFGPUCA----F---', '2', [4.3, 49.045]),
    unit('10031000151303000000', 'B/3', [4.36, 49.03]),
    unit('SFGPUCIM---E---', 'C/4', [4.455, 49.065]),
    // Hostile: a mechanized infantry company (2525D), an armoured company (2525C)
    unit('10061000151211020000', '', [4.3, 49.2]),
    unit('SHGPUCA----E---', '', [4.43, 49.195]),
  ],
};

/** A graphic: its code, its control points (longitude, latitude), its name, its width (an axis's, metres) */
export interface Graphic {
  sidc: string;
  points: [number, number][];
  options?: { name?: string; width?: number };
}

export const GRAPHICS: Graphic[] = [
  // The boundary between two brigades (2525D: friend, its echelon 18 a brigade's, X)
  {
    sidc: '10032500181101000000',
    points: [
      [4.36, 49.0],
      [4.355, 49.12],
      [4.37, 49.25],
    ],
  },
  // Phase line BLUE (2525C)
  {
    sidc: 'GFGPGLP----KUSX',
    points: [
      [4.18, 49.14],
      [4.35, 49.15],
      [4.52, 49.14],
    ],
    options: { name: 'BLUE' },
  },
  // The main attack (2525D) and the supporting attack (2525C), to their objectives
  {
    sidc: '10032500001514030000',
    points: [
      [4.26, 49.075],
      [4.275, 49.13],
      [4.295, 49.18],
    ],
    options: { name: 'GOLD', width: 2500 },
  },
  {
    sidc: 'GFGPOLAGS------',
    points: [
      [4.45, 49.08],
      [4.44, 49.175],
    ],
    options: { width: 1800 },
  },
  // Objective EAGLE (2525D)
  {
    sidc: '10032500001517000000',
    points: [
      [4.27, 49.19],
      [4.33, 49.19],
      [4.34, 49.215],
      [4.28, 49.22],
    ],
    options: { name: 'EAGLE' },
  },
  // A planned assembly area, OAK (2525C, status A: dashed)
  {
    sidc: 'GFGAGAA--------',
    points: [
      [4.4, 49.015],
      [4.47, 49.015],
      [4.47, 49.045],
      [4.4, 49.045],
    ],
    options: { name: 'OAK' },
  },
];

/** The symbols' size (milsymbol's, CSS pixels) */
export const SIZE = 28;
