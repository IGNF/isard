/** Small numeric helpers shared by the page and the workers */

/** `value` kept within `min` and `max` */
export const clamp = (value: number, min: number, max: number): number => Math.max(min, Math.min(max, value));
