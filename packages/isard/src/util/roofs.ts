/**
 * The roofs of the buildings as the engine builds them (`RoofShape::number`): the shapes of OpenStreetMap's
 * `roof:shape`, those it does not draw as the nearest of them, or generated from a building's outline
 */

import { EARTH_METRES } from './geo.ts';
import { isRecord } from './guards.ts';

/** OpenStreetMap's `roof:shape` as the engine's roofs (1 flat, 2 hipped, 3 gabled, 4 pyramidal, 5 mansard) */
const ROOF_SHAPES: Readonly<Record<string, number>> = {
  flat: 1,
  skillion: 1,
  hipped: 2,
  'half-hipped': 2,
  side_hipped: 2,
  dome: 2,
  onion: 2,
  round: 2,
  gabled: 3,
  saltbox: 3,
  pyramidal: 4,
  cone: 4,
  mansard: 5,
  gambrel: 5,
};

/** A roof generated from its building's outline (`shapes::GENERATED_ROOF`) */
export const GENERATED_ROOF = 255;

/** The engine's number of a roof shape (`roof:shape`, or `generated`); undefined for a shape it does not know */
export const roofNumber = (shape: string): number | undefined =>
  shape === 'generated' ? GENERATED_ROOF : ROOF_SHAPES[shape];

/** How the buildings' roofs are made: from their data (`roof:shape`, `roof:height`; flat without), generated where
 * they have none, or all flat */
export type RoofMode = 'data' | 'generated' | 'flat';

/** The first of a feature's properties `names` it has */
const property = (p: unknown, names: readonly string[]): unknown =>
  isRecord(p) ? names.map((n) => p[n]).find((v) => v !== undefined) : undefined;

/** A building's roof shape by the `mode`, from its properties (`roof:shape` or `roof_shape`): one the engine knows,
 * else generated in `generated`; undefined for none (flat) */
export const roofShapeOf = (properties: unknown, mode: RoofMode): string | undefined => {
  const shape = property(properties, ['roof:shape', 'roof_shape']);

  if (mode === 'flat') return undefined;
  if (typeof shape === 'string' && ROOF_SHAPES[shape] !== undefined) return shape;

  return mode === 'generated' ? 'generated' : undefined;
};

/** A building's roof height from its properties (`roof:height` or `roof_height`; not a number: as its slopes make it) */
export const roofHeightOf = (properties: unknown): number =>
  Number(property(properties, ['roof:height', 'roof_height']) ?? Number.NaN);

/** Metres per Mercator unit at a Mercator y (towards the south, [0, 1]): a roof's slopes run in metres */
export const metresAt = (y: number): number => EARTH_METRES * Math.cos(Math.atan(Math.sinh(Math.PI * (1 - 2 * y))));
