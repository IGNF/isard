/** The numbers a model layer's engine calls take (`city/models.api.ts`, generated from the Rust declarations): its
 * instances packed and their paths, its glow, its highlight, its clip; an instance's position read back */

import type { ModelAnimation, ModelGlow, ModelHighlight, ModelInstance, ModelPosition } from '../types.api.ts';
import { parseColor } from '../util/color.ts';
import type { Engine } from '../wasm/isard_webgpu.js';

/** The numbers of instances for the engine: longitude, latitude, altitude, heading, pitch, roll, scale */
const instanceNumbers = (instances: readonly ModelInstance[]): Float64Array => {
  const out = new Float64Array(instances.length * 7);

  instances.forEach(({ lonLat, path, altitude = 0, heading = 0, pitch = 0, roll = 0, scale = 1 }, i) => {
    const [lon = Number.NaN, lat = Number.NaN] = lonLat ?? path?.points[0] ?? [];

    out.set([lon, lat, altitude, heading, pitch, roll, scale], i * 7);
  });

  return out;
};

/** The paths of instances for the engine: the instance of each, the times and points of all, the points of each */
const pathNumbers = (instances: readonly ModelInstance[]) => {
  const moving = instances.flatMap(({ path }, i) => (path ? [{ i, path }] : []));

  return {
    indices: Uint32Array.from(moving.map(({ i }) => i)),
    times: Float64Array.from(moving.flatMap(({ path }) => path.times.map(Number))),
    points: Float64Array.from(
      moving.flatMap(({ path }) => path.points.flatMap(([lon = 0, lat = 0, altitude = 0]) => [lon, lat, altitude])),
    ),
    lengths: Uint32Array.from(moving.map(({ path }) => Math.min(path.points.length, path.times.length))),
  };
};

/** @internal The instances as the engine takes them: seven numbers each, and their paths */
export const modelNumbers = (instances: readonly ModelInstance[]) => ({
  instances: instanceNumbers(instances),
  ...pathNumbers(instances),
});

/** The instances to engine `engine`'s layer `id`, their paths placed at the map's time it has; numbers already packed
 * (seven each) sent as they are */
export const sendInstances = (engine: Engine, id: number, instances: readonly ModelInstance[] | Float64Array): void => {
  if (instances instanceof Float64Array) {
    engine.setModelInstances(id, instances);

    return;
  }

  const numbers = modelNumbers(instances);

  engine.setModelInstances(id, numbers.instances);
  if (numbers.indices.length > 0)
    engine.setModelPaths(id, numbers.indices, numbers.times, numbers.points, numbers.lengths);
};

/** The glow to engine `engine`'s layer `id`: its height and linear color; none as a height that is not a number */
export const sendGlow = (engine: Engine, id: number, glow: ModelGlow | undefined): void => {
  const [r = 0, g = 0, b = 0] = glow ? parseColor(glow.color) : [];

  engine.setModelGlow(id, glow ? glow.from : Number.NaN, r, g, b);
};

/** The highlight to engine `engine`'s layer `id`: its feature and color (amber by default); none as a feature that is
 * not a number */
export const sendHighlight = (engine: Engine, id: number, highlight: ModelHighlight | undefined): void => {
  const [r = 0, g = 0, b = 0] = highlight ? parseColor(highlight.color ?? '#ffb000') : [];

  engine.setModelHighlight(id, highlight ? highlight.feature : Number.NaN, r, g, b);
};

/** The clip to engine `engine`'s layer `id`: by its name ('' its first), its speed, the time it follows; none at rest */
export const sendAnimation = (engine: Engine, id: number, animation: ModelAnimation | undefined): void => {
  engine.setModelAnimation(
    id,
    animation ? (animation.clip ?? '') : undefined,
    animation?.speed ?? 1,
    animation?.clock ?? false,
  );
};

/** An instance's position as the engine gives it (longitude, latitude, altitude, heading), undefined for none */
export const positionOf = (numbers: Float64Array | undefined): ModelPosition | undefined => {
  const [lon, lat, altitude, heading] = numbers ?? [];

  if (lon === undefined || lat === undefined || altitude === undefined || heading === undefined) return undefined;

  return { lonLat: [lon, lat], altitude, heading };
};
