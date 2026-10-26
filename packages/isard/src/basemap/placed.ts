/**
 * Things placed by a vector basemap's workers in its tiles (trees, street lamps, street furniture), as they send them
 * to the page: so many numbers each.
 */

/** Numbers of a thing placed: longitude, latitude, scale, heading (degrees), rank (in [0, 1): far from the view, the
 * page keeps the lowest) and kind (its model among those of its kinds) */
export const PLACED_NUMBERS = 6;

/** Where its rank is among its numbers */
export const PLACED_RANK = 4;

/** Where its kind is among its numbers */
export const PLACED_KIND = 5;

/** A heading for a number, the same each time, near numbers turned far apart (7919, a prime) */
export const turned = (n: number): number => (n * 7919) % 360;

/** The kinds of furniture placed by the workers, in the order of their numbers (`PLACED_KIND`) */
export const FURNITURE = ['shelter', 'bin', 'postbox', 'fountain', 'rack', 'bench'] as const;
