/** What a model layer's engine calls take (`generated/city/models.ts`, generated from the Rust declarations): its
 * file's URL, its instances packed and their paths, its glow, its highlight, its clip, its storeys shown; an instance's
 * position, an IFC model's summary and elements read back */

import type { ModelGiven } from '../decoding/tasks.ts';
import type { ModelOptions } from '../generated/city/models.ts';
import type {
  IfcElement,
  IfcSummary,
  ModelAnimation,
  ModelGlow,
  ModelHighlight,
  ModelInstance,
  ModelPosition,
} from '../generated/types.ts';
import type { Engine } from '../generated/wasm/isard_webgpu.js';
import { absoluteUrl } from '../util/absolute-url.ts';
import { colorOf } from '../util/color.ts';
import type { Feature } from '../util/geojson.ts';
import { timeMs } from '../util/time.ts';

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
  // A path as long as the shorter of its lists: the engine reads the times and points of all, one after the other
  const moving = instances.flatMap(({ path }, i) => {
    const length = path ? Math.min(path.points.length, path.times.length) : 0;

    return path ? [{ i, length, times: path.times.slice(0, length), points: path.points.slice(0, length) }] : [];
  });

  return {
    indices: Uint32Array.from(moving.map(({ i }) => i)),
    times: Float64Array.from(moving.flatMap(({ times }) => times.map((time) => timeMs('path: times', time)))),
    points: Float64Array.from(
      moving.flatMap(({ points }) => points.flatMap(([lon = 0, lat = 0, altitude = 0]) => [lon, lat, altitude])),
    ),
    lengths: Uint32Array.from(moving.map(({ length }) => length)),
  };
};

/** @internal The instances as the engine takes them: seven numbers each, and their paths */
export const modelNumbers = (instances: readonly ModelInstance[]) => ({
  instances: instanceNumbers(instances),
  ...pathNumbers(instances),
});

/** What the page gave with a model's file, by its URL (the `blob:` one of its bytes), until the layer is removed: a
 * COLLADA document's textures (`ModelOptions.images`, the `blob:` URL of each by its path), web-ifc's folder
 * (`ModelOptions.webIfc`); `layers` of the same file have it */
const given = new Map<string, { with: ModelGiven; layers: number }>();

/** Keeps what a layer gave with the file at `url`; what forgets it, once the last layer of the file is removed */
const keepGiven = (url: string, model: ModelGiven): (() => void) => {
  given.set(url, { with: model, layers: (given.get(url)?.layers ?? 0) + 1 });

  return () => {
    const kept = given.get(url);

    if (kept && kept.layers > 1) given.set(url, { ...kept, layers: kept.layers - 1 });
    else given.delete(url);
  };
};

/** @internal What the page gave with the model file at `url`: a COLLADA document's textures, the URL of each by its
 * path in the document, web-ifc's folder; none for a file given nothing */
export const givenWith = (url: string): ModelGiven | undefined => given.get(url)?.with;

/** @internal A model layer's file as the engine takes it, made once when the layer is made: its URL against the page
 * (the decoding workers fetch it, and a relative URL would be theirs), or a `blob:` URL of the page's bytes, with
 * one for each texture given with them (`givenWith`), let go by `release` once the layer is removed; its altitudes'
 * reference, its format; or the name of a model isard makes (`builtIn`, its URL then naming it in errors) and a tree's
 * colors */
export const modelFile = ({ url, data, images, altitudeReference, format, webIfc, builtIn, colors }: ModelOptions) => {
  if (builtIn) {
    // A color not given: NaN, the model's own
    const color = (c: readonly number[] | undefined) => c ?? [Number.NaN, 0, 0, 0];
    const given = colors && Float32Array.from([...color(colors.trunk), ...color(colors.crown)]);

    return { url: `isard:${builtIn}`, altitudeReference, format, builtIn, colors: given, release: () => undefined };
  }
  if (data) {
    const blob = URL.createObjectURL(new Blob([data]));
    const textures = Object.fromEntries(
      Object.entries(images ?? {}).map(([path, bytes]) => [path, URL.createObjectURL(new Blob([bytes]))]),
    );

    const forget = keepGiven(blob, { images: textures, ...(webIfc ? { webIfc } : {}) });
    const release = () => {
      forget();
      [blob, ...Object.values(textures)].forEach((made) => {
        URL.revokeObjectURL(made);
      });
    };

    return { url: blob, altitudeReference, format, builtIn, colors: undefined, release };
  }
  if (!url) throw new Error('isard: a model needs a url or data');

  const href = absoluteUrl(url);
  const release = webIfc ? keepGiven(href, { webIfc }) : () => undefined;

  return {
    url: href,
    altitudeReference,
    format,
    builtIn,
    colors: undefined,
    release,
  };
};

/** @internal The instances to engine `engine`'s layer `id`, their paths placed at the map's time it has; numbers already packed
 * (seven each) sent as they are; none: the model where its file places it */
export const sendInstances = (
  engine: Engine,
  id: number,
  instances: readonly ModelInstance[] | Float64Array | undefined,
): void => {
  if (instances === undefined || instances instanceof Float64Array) {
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
  const [r = 0, g = 0, b = 0] = glow ? colorOf('glow: color', glow.color) : [];

  engine.setModelGlow(id, glow ? glow.from : Number.NaN, r, g, b);
};

/** @internal The highlight to engine `engine`'s layer `id`: its feature and color (amber by default); none as a feature that is
 * not a number */
export const sendHighlight = (engine: Engine, id: number, highlight: ModelHighlight | undefined): void => {
  const [r = 0, g = 0, b = 0] = highlight ? colorOf('highlight: color', highlight.color ?? '#ffb000') : [];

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

/** @internal An IFC model's summary as the engine keeps it, its place left out when the file has none */
export const ifcOf = (summary: IfcSummary | undefined): IfcSummary | undefined => {
  if (!summary) return undefined;

  const { place, storeys, elements } = summary;

  // No place: `null` in the summary
  return { ...(place ? { place } : {}), storeys, elements };
};

/** @internal An IFC model's element as a picked feature: its class, name and storey (`pickFeature` adds its properties'
 * sets) */
export const featureOf = (element: IfcElement | undefined): Feature | undefined =>
  element && {
    type: 'Feature',
    properties: { class: element.class, name: element.name, storey: element.storey },
    geometry: null,
  };
