/**
 * Where the sun stands in the sky: its azimuth and altitude at a place and time, from its ecliptic position (the
 * low-precision formulas of the Astronomical Almanac: within a few hundredths of a degree from 1950 to 2050, far
 * finer than a shadow needs)
 */

import type { LonLat } from '../types.ts';
import { RAD } from './geo.ts';

/** The sun's azimuth (degrees clockwise from north) and altitude (degrees above the horizon) at `lonLat` at `date` */
export const sunPosition = (date: Date, [lon, lat]: LonLat): { azimuth: number; altitude: number } => {
  // Days since J2000.0 (noon on the 1st of January 2000, UTC)
  const d = date.getTime() / 86_400_000 - 10_957.5;
  const g = (357.529 + 0.985_600_28 * d) * RAD;
  const q = 280.459 + 0.985_647_36 * d;
  // Its ecliptic longitude, the obliquity of the ecliptic, then its right ascension and declination
  const l = (q + 1.915 * Math.sin(g) + 0.02 * Math.sin(2 * g)) * RAD;
  const e = (23.439 - 0.000_000_36 * d) * RAD;
  const ra = Math.atan2(Math.cos(e) * Math.sin(l), Math.cos(l));
  const dec = Math.asin(Math.sin(e) * Math.sin(l));
  // Its hour angle at the place, from the sidereal time at Greenwich
  const gmst = 280.460_618_37 + 360.985_647_366_29 * d;
  const h = (gmst + lon) * RAD - ra;
  const phi = lat * RAD;
  const altitude = Math.asin(Math.sin(phi) * Math.sin(dec) + Math.cos(phi) * Math.cos(dec) * Math.cos(h));
  const azimuth = Math.atan2(-Math.sin(h), Math.tan(dec) * Math.cos(phi) - Math.sin(phi) * Math.cos(h));

  return { azimuth: (((azimuth / RAD) % 360) + 360) % 360, altitude: altitude / RAD };
};
