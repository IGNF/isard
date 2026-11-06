/** A radar's coverage over the valley of Grenoble (TypeScript, React, web component and React Native): where it stands, what it covers */
import type { ViewshedOptions } from 'isard';

/** The valley from the north-west, the Belledonne range beyond */
export const CAMERA = { center: [5.78, 45.17] as [number, number], zoom: 10.6, pitch: 58, bearing: 125 };

/** Altitudes of the coverage the panel offers (metres) */
export const ALTITUDES = [1500, 2500, 4000];

/** The radar on the Croix de Chamrousse (2253 m), 15 m up, all round, 40 km; its coverage at `altitude` */
export const radar = (altitude: number): ViewshedOptions => ({
  position: [5.9053, 45.1242],
  height: 15,
  range: 40_000,
  altitude,
  visibleColor: '#2f9e44',
  hiddenColor: '#e03131',
  opacity: 0.6,
});
