/** The French overseas territories, each drawn flat in its own grid (a UTM zone on GRS 80, as the IGN maps it): its
 * projection, and a view of it over the relief */
import type { LonLat, TransverseProjection } from 'isard';

export interface Territory {
  name: string;
  projection: TransverseProjection;
  center: LonLat;
  zoom: number;
  pitch: number;
  bearing: number;
}

export const TERRITORIES = {
  // La Soufrière, RGAF09 UTM 20 N
  guadeloupe: {
    name: 'Guadeloupe',
    projection: 'EPSG:5490',
    center: [-61.66, 16.044],
    zoom: 12.6,
    pitch: 55,
    bearing: 20,
  },
  // The Montagne Pelée, the same grid
  martinique: {
    name: 'Martinique',
    projection: 'EPSG:5490',
    center: [-61.165, 14.81],
    zoom: 12.6,
    pitch: 55,
    bearing: -20,
  },
  // Cayenne, RGFG95 UTM 22 N
  guyane: { name: 'Guyane', projection: 'EPSG:2972', center: [-52.33, 4.93], zoom: 12.8, pitch: 45, bearing: 0 },
  // The Piton de la Fournaise, RGR92 UTM 40 S
  reunion: {
    name: 'La Réunion',
    projection: 'EPSG:2975',
    center: [55.71, -21.244],
    zoom: 12.2,
    pitch: 55,
    bearing: 30,
  },
  // Mamoudzou, RGM04 UTM 38 S
  mayotte: { name: 'Mayotte', projection: 'EPSG:4471', center: [45.2, -12.79], zoom: 12.4, pitch: 45, bearing: 0 },
} satisfies Record<string, Territory>;

export type TerritoryName = keyof typeof TERRITORIES;

const isTerritory = (name: string): name is TerritoryName => name in TERRITORIES;

/** The territory the page asks for (`?territory=reunion`), Guadeloupe by default */
export const territoryOf = (search: string): TerritoryName => {
  const name = new URLSearchParams(search).get('territory') ?? '';

  return isTerritory(name) ? name : 'guadeloupe';
};
