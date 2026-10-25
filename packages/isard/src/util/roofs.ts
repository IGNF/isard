/**
 * The roofs of the buildings as the engine builds them (`RoofShape::number`): the shapes of OpenStreetMap's
 * `roof:shape`, those it does not draw as the nearest of them, or generated from a building's outline
 */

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

/** The Earth's circumference (metres) */
const EARTH_METRES = 40_075_016.686;

/** The engine's number of a roof shape (`roof:shape`, or `generated`); undefined for a shape it does not know */
export const roofNumber = (shape: string): number | undefined =>
  shape === 'generated' ? GENERATED_ROOF : ROOF_SHAPES[shape];

/** Metres per Mercator unit at a Mercator y (towards the south, [0, 1]): a roof's slopes run in metres */
export const metresAt = (y: number): number => EARTH_METRES * Math.cos(Math.atan(Math.sinh(Math.PI * (1 - 2 * y))));
