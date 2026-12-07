/** What a model layer's engine calls take (`city/models.api.ts`, generated from the Rust declarations): its file's URL,
 * its instances packed and their paths, its glow, its highlight, its clip; an instance's position read back */

import type { ModelAnimation, ModelGlow, ModelHighlight, ModelInstance, ModelPosition } from '../types.api.ts';
import { parseColor } from '../util/color.ts';
import type { Engine } from '../wasm/isard_webgpu.js';
import type { ModelOptions } from './models.api.ts';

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

/** The textures the page gave with a COLLADA document's bytes (`ModelOptions.images`): by the document's `blob:` URL,
 * the `blob:` URL of each by its path, until the layer is removed */
const given = new Map<string, Record<string, string>>();

/** @internal The textures the page gave with the model file at `url` (`ModelOptions.images`), the URL of each by its
 * path in the document; none for a file the page did not give */
export const givenImages = (url: string): Record<string, string> | undefined => given.get(url);

/** @internal A model layer's file as the engine takes it, made once when the layer is made: its URL against the page
 * (the decoding workers fetch it, and a relative URL would be theirs), or a `blob:` URL of the page's bytes, with
 * one for each texture given with them (`givenImages`), let go by `release` once the layer is removed; its altitudes'
 * reference, its format */
export const modelFile = ({ url, data, images, altitudeReference, format }: ModelOptions) => {
  if (data) {
    const blob = URL.createObjectURL(new Blob([data]));
    const textures = Object.fromEntries(
      Object.entries(images ?? {}).map(([path, bytes]) => [path, URL.createObjectURL(new Blob([bytes]))]),
    );

    given.set(blob, textures);

    const release = () => {
      given.delete(blob);
      [blob, ...Object.values(textures)].forEach((made) => {
        URL.revokeObjectURL(made);
      });
    };

    return { url: blob, altitudeReference, format, release };
  }
  if (!url) throw new Error('isard: a model needs a url or data');

  const base = typeof document === 'undefined' ? undefined : document.baseURI;

  return { url: base ? new URL(url, base).href : url, altitudeReference, format, release: () => undefined };
};

/** @internal The instances to engine `engine`'s layer `id`, their paths placed at the map's time it has; numbers already packed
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

/** @internal The glow to engine `engine`'s layer `id`: its height and linear color; none as a height that is not a number */
export const sendGlow = (engine: Engine, id: number, glow: ModelGlow | undefined): void => {
  const [r = 0, g = 0, b = 0] = glow ? parseColor(glow.color) : [];

  engine.setModelGlow(id, glow ? glow.from : Number.NaN, r, g, b);
};

/** @internal The highlight to engine `engine`'s layer `id`: its feature and color (amber by default); none as a feature that is
 * not a number */
export const sendHighlight = (engine: Engine, id: number, highlight: ModelHighlight | undefined): void => {
  const [r = 0, g = 0, b = 0] = highlight ? parseColor(highlight.color ?? '#ffb000') : [];

  engine.setModelHighlight(id, highlight ? highlight.feature : Number.NaN, r, g, b);
};

/** When each clip on the frames' time started (`performance.now()`): sent again to a new engine, it plays on */
const started = new WeakMap<ModelAnimation, number>();

/** @internal The clip to engine `engine`'s layer `id`: by its name ('' its first), its speed, the time it follows, when it
 * started (the first time it is sent); none at rest */
export const sendAnimation = (engine: Engine, id: number, animation: ModelAnimation | undefined): void => {
  const since = animation ? (started.get(animation) ?? performance.now()) : 0;

  if (animation) started.set(animation, since);
  engine.setModelAnimation(
    id,
    animation ? (animation.clip ?? '') : undefined,
    animation?.speed ?? 1,
    animation?.clock ?? false,
    since,
  );
};

/** @internal An instance's position as the engine gives it (longitude, latitude, altitude, heading), undefined for none */
export const positionOf = (numbers: Float64Array | undefined): ModelPosition | undefined => {
  const [lon, lat, altitude, heading] = numbers ?? [];

  if (lon === undefined || lat === undefined || altitude === undefined || heading === undefined) return undefined;

  return { lonLat: [lon, lat], altitude, heading };
};
