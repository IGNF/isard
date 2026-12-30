/**
 * A position as isard takes it everywhere, in a module of its own so that the geodesy modules' facade
 * (`generated/geodesy/geodesy.ts`, which the workers import) names it without bringing in `types.ts` and the map;
 * `types.ts` exports it with the rest of the public types.
 */

/** A longitude and a latitude, in degrees */
export type LonLat = [lon: number, lat: number];
