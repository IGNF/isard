/**
 * The controllers of an immersive session (#185): where a ray meets the map, a point of the room as a point of the
 * map, and the gestures moving the map in the room (a hand gripping drags it, two hands gripping scale and turn it).
 * Plain arithmetic on the session's placement, as `Engine.renderXrTexture` places the map (`engine::xr`): the room's x east,
 * -z north, y up, turned by the heading and scaled; the map's point at the room's origin, `lift` metres above its floor.
 */

import type { LonLat } from '../types.ts';
import { RAD } from '../util/geo.ts';

/** Where the map stands in the room, every number set */
export interface Placed {
  center: LonLat;
  altitude: number;
  scale: number;
  heading: number;
  lift: number;
}

export type Vec3 = readonly [x: number, y: number, z: number];

/** WGS84's semi-major axis (metres) and squared eccentricity */
const A = 6_378_137;
const E2 = 6.694_379_990_14e-3;

/** Metres east and north of the map's point at the room's origin, for a horizontal offset of the room */
const metres = (p: Placed, [x, , z]: Vec3): [east: number, north: number] => {
  const [e, n] = [x * p.scale, -z * p.scale];
  const [cos, sin] = [Math.cos(p.heading * RAD), Math.sin(p.heading * RAD)];

  return [e * cos + n * sin, -e * sin + n * cos];
};

/** Degrees of longitude and latitude a metre east and north at `latitude` (the ellipsoid's radii of curvature) */
const degreesPerMetre = (latitude: number): [lon: number, lat: number] => {
  const sin = Math.sin(latitude * RAD);
  const w = 1 - E2 * sin * sin;
  const normal = A / Math.sqrt(w);
  const meridian = (A * (1 - E2)) / (w * Math.sqrt(w));

  return [1 / (normal * Math.cos(latitude * RAD) * RAD), 1 / (meridian * RAD)];
};

/** The point of the map under a point of the room (its height left out) */
export const toMap = (p: Placed, point: Vec3): LonLat => {
  const [east, north] = metres(p, point);
  const [lon, lat] = degreesPerMetre(p.center[1]);

  return [p.center[0] + east * lon, p.center[1] + north * lat];
};

/** The placement moved so that `lonLat` stands under `point` of the room, its scale and heading kept */
export const anchor = (p: Placed, point: Vec3, lonLat: LonLat): Placed => {
  const [east, north] = metres(p, point);
  // The degrees a metre at the new center's latitude, as `toMap` takes them: a first guess at the point's, then again
  const at = (latitude: number): LonLat => {
    const [lon, lat] = degreesPerMetre(latitude);

    return [lonLat[0] - east * lon, lonLat[1] - north * lat];
  };

  return { ...p, center: at(at(lonLat[1])[1]) };
};

/** Where a ray from `origin` along `direction` (room metres) meets the map's ground (the plane at its point's altitude,
 * `lift` above the floor) within `reach` metres; undefined pointing up or past its reach */
export const groundHit = (p: Placed, origin: Vec3, direction: Vec3, reach: number): Vec3 | undefined => {
  const [dx, dy, dz] = direction;
  const length = Math.hypot(dx, dy, dz);

  if (dy >= 0 || length === 0) return undefined;

  const t = (p.lift - origin[1]) / dy;

  if (t < 0 || t * length > reach) return undefined;

  return [origin[0] + t * dx, p.lift, origin[2] + t * dz];
};

/** A hand gripping: the point of the map it holds, the room's height it took it at */
interface Grip {
  at: Vec3;
  held: LonLat;
  lift: number;
}

/** Both hands gripping: what they held as they took the map */
interface Pinch {
  distance: number;
  angle: number;
  scale: number;
  heading: number;
  middle: LonLat;
  lift: number;
  height: number;
}

const horizontal = (a: Vec3, b: Vec3): [dx: number, dz: number] => [b[0] - a[0], b[2] - a[2]];
const middleOf = (a: Vec3, b: Vec3): Vec3 => [(a[0] + b[0]) / 2, (a[1] + b[1]) / 2, (a[2] + b[2]) / 2];
/** The smallest distance between two hands a pinch scales by: closer, its ratio would jump */
const MIN_PINCH = 0.02;

/** A pinch of the hands at `a` and `b` taking the map as `p` places it */
const pinchOf = (p: Placed, a: Vec3, b: Vec3): Pinch => {
  const [dx, dz] = horizontal(a, b);
  const middle = middleOf(a, b);

  return {
    distance: Math.max(Math.hypot(dx, dz), MIN_PINCH),
    angle: Math.atan2(dz, dx),
    scale: p.scale,
    heading: p.heading,
    middle: toMap(p, middle),
    lift: p.lift,
    height: middle[1],
  };
};

/**
 * The hands gripping the map, keyed by their input source: one drags it (the point it took following it, up and down
 * too: the map's lift), two scale it by their distance and turn it by their direction (round the point between them)
 */
export class Hands<K> {
  private grips = new Map<K, Grip>();
  private pinch: Pinch | undefined;

  /** A hand grips at `at` (room metres) */
  grip(p: Placed, hand: K, at: Vec3): void {
    this.grips.set(hand, { at, held: toMap(p, at), lift: p.lift });
    this.pinch = undefined;

    // The second hand: the pinch starts from where both took the map
    const [first, second] = [...this.grips.values()];

    if (first && second) this.pinch = pinchOf(p, first.at, second.at);
  }

  /** A hand lets go: the other, if gripping, drags from where it is now */
  release(p: Placed, hand: K, positions: ReadonlyMap<K, Vec3>): void {
    this.grips.delete(hand);
    this.pinch = undefined;
    for (const [other] of this.grips) {
      const at = positions.get(other);

      if (at) this.grips.set(other, { at, held: toMap(p, at), lift: p.lift });
    }
  }

  get gripping(): boolean {
    return this.grips.size > 0;
  }

  /** The placement the gripping hands, now at `positions`, set; `p` itself when no hand grips */
  move(p: Placed, positions: ReadonlyMap<K, Vec3>): Placed {
    const held = [...this.grips].flatMap(([hand, grip]) => {
      const at = positions.get(hand);

      return at ? [{ grip, at }] : [];
    });
    const [first, second] = held;

    if (!first) return p;
    if (!second) {
      const lift = first.grip.lift + first.at[1] - first.grip.at[1];

      return anchor({ ...p, lift }, first.at, first.grip.held);
    }

    const [dx, dz] = horizontal(first.at, second.at);
    const middle = middleOf(first.at, second.at);

    this.pinch ??= pinchOf(p, first.at, second.at);

    const pinch = this.pinch;
    const scale = (pinch.scale * pinch.distance) / Math.max(Math.hypot(dx, dz), MIN_PINCH);
    // The hands turned by some angle in the room (from x toward z): the map turns with them
    const heading = pinch.heading - (Math.atan2(dz, dx) - pinch.angle) / RAD;
    const lift = pinch.lift + middle[1] - pinch.height;

    return anchor({ ...p, scale, heading, lift }, middle, pinch.middle);
  }
}
