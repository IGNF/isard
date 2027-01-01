/**
 * Panoramax's style, a text the page builds itself: asking for it compiles no module (Panoramax's reads are in
 * `generated/imagery/panoramax.ts`, on the Panoramax module)
 */

/** The IGN's Panoramax instance, the Rust reads' default too (`isard_layers::imagery::panoramax::API`; a test keeps the
 * two the same) */
export const PANORAMAX_API = 'https://panoramax.ign.fr/api';

/** Panoramax's style of an instance (`api`, default the IGN's): its sequences (lines), its photos (circles, from zoom
 * 15: their `id`, `heading`, `type`: `flat` or `equirectangular`, `ts`) and their density far away, for
 * `map.vectorTiles({ style })` */
export const panoramaxStyle = (api = PANORAMAX_API): string => `${api}/map/style.json`;
