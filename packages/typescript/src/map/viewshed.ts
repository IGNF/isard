/** The viewshed's observers checked, then given to the engine in the arrays it reads. */

import { rgb } from '../settings.ts';
import type { ViewshedOptions } from '../types.ts';
import type { Engine } from '../wasm/isard_webgpu.js';

/** A value as an error message shows it */
const shown = (value: unknown): string => {
  try {
    return JSON.stringify(value) ?? String(value);
  } catch {
    return String(value);
  }
};

const isObserver = (value: unknown): value is ViewshedOptions =>
  typeof value === 'object' && value !== null && !Array.isArray(value);

/** A position in degrees: a longitude and a latitude, finite, the latitude within the poles */
const isPosition = (value: unknown): boolean =>
  Array.isArray(value) &&
  value.length >= 2 &&
  value.slice(0, 2).every((v) => typeof v === 'number' && Number.isFinite(v)) &&
  Math.abs(value[1]) <= 90;

/** One observer checked: an object with its position as `[longitude, latitude]` */
const checked = (observer: unknown, index: number, of: number): ViewshedOptions => {
  const which = of > 1 ? `observer ${index}` : 'observer';

  if (!isObserver(observer)) {
    throw new TypeError(
      `isard: setViewshed takes an observer, { position: [longitude, latitude] }, or an array of them; its ${which} is ${shown(observer)}`,
    );
  }
  if (!isPosition(observer.position)) {
    throw new TypeError(
      `isard: setViewshed's ${which} needs its position as [longitude, latitude] in degrees, not ${shown(observer.position)}`,
    );
  }

  return observer;
};

/**
 * The observers of a viewshed option (none, one, or several), checked: what TypeScript would have refused (a
 * position missing, `{ lng, lat }`, a bare `[lon, lat]`) throws a message saying what is expected, rather than a
 * `TypeError` deep in the map or an observer put at 0° 0° by the engine
 */
export const viewshedObservers = (
  options: ViewshedOptions | readonly ViewshedOptions[] | undefined,
): readonly ViewshedOptions[] => {
  if (options === undefined || options === null) return [];

  const list: readonly unknown[] = Array.isArray(options) && !isPosition(options) ? options : [options];

  return list.map((observer, i) => checked(observer, i, list.length));
};

/** Sets the viewshed of the engine from checked observers, or clears it without any; true if one is set (a frame to
 * draw) */
export const applyViewshed = (engine: Engine, observers: readonly ViewshedOptions[]): boolean => {
  const [first] = observers;

  if (!first) {
    engine.clearViewshed();

    return false;
  }
  engine.setViewshed(
    new Float64Array(
      observers.flatMap((o) => [
        o.position[0],
        o.position[1],
        o.height ?? 1.7,
        o.range ?? 1000,
        ...(o.direction === undefined
          ? [Number.NaN, 0, 0, 0]
          : [o.direction, o.tilt ?? 0, o.fov ?? 60, o.verticalFov ?? 40]),
      ]),
    ),
    new Float32Array(rgb(first.visibleColor ?? '#2f9e44')),
    new Float32Array(rgb(first.hiddenColor ?? '#e03131')),
    first.opacity ?? 0.7,
    new Float32Array(first.coneColor ? rgb(first.coneColor) : []),
    new Float64Array([first.altitude ?? Number.NaN, first.volume ? 1 : 0]),
  );

  return true;
};
