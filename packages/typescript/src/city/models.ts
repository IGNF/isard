/** glTF models drawn at many positions as a layer: their instances (standing, or moving along paths at the map's
 * time), their animations, their glow, their highlight */

import type { Position } from '../data/features.ts';
import { Layer, sendDrape } from '../layers/layers.ts';
import type { Drape, LayerHost, LonLat, Placement } from '../types.ts';
import { parseColor } from '../util/color.ts';
import type { Engine } from '../wasm/isard_webgpu.js';

/** A path a model moves along, at the map's time (`GeoMap.setTime`, `play`): its points and the times it passes them,
 * in increasing order; before its first time it waits at its first point, after its last it stays at its last */
export interface ModelPath {
  /** Longitude, latitude and an altitude (metres, as the instance's `altitude`; 0 without) */
  points: readonly Position[];
  times: readonly (Date | number)[];
}

/** Where and how a model stands */
export interface ModelInstance {
  /** Where it stands; along its `path` instead when it has one */
  lonLat?: LonLat;
  /** Moves along it at the map's time, its heading the path's bearing (plus its own `heading`: a model whose front is
   * not glTF's +Z), turning smoothly at its points */
  path?: ModelPath;
  /** Metres above the ground (or above the ellipsoid, `altitudeReference: 'sea'`); 0 by default */
  altitude?: number;
  /** Degrees clockwise from the north of the model's front (glTF +Z); 0 by default */
  heading?: number;
  /** Degrees, nose up */
  pitch?: number;
  /** Degrees, right side down */
  roll?: number;
  /** 1 by default: the model's metres */
  scale?: number;
}

/** A clip of the model's animations played (glTF `animations`): its nodes moved, its skins bending its meshes, its
 * morph targets blended at their weights; every instance at the same point of the clip */
export interface ModelAnimation {
  /** The clip, by its name in the file (default its first) */
  clip?: string;
  /** Seconds of the clip a second (default 1; 0 holds it) */
  speed?: number;
  /** At the map's time (`GeoMap.setTime`, `play`: played and stopped with its clock, `speed` seconds of the clip a
   * second of the map, the clip where the map's time puts it, whenever the layer was made) rather than the page's,
   * played from the layer's creation (default false) */
  clock?: boolean;
}

export interface ModelOptions extends Placement {
  /** URL of a glTF binary (`.glb`): meshes, textures, Draco, meshopt, KTX2, as in 3D Tiles; or its bytes (`data`) */
  url?: string;
  data?: ArrayBuffer | ArrayBufferView<ArrayBuffer>;
  instances: readonly ModelInstance[];
  /** What the altitudes are above: `'ground'` (the relief, the default) or `'sea'` (the ellipsoid) */
  altitudeReference?: 'ground' | 'sea';
  /** A raster layer draped on the faces looking up (`setDrape`): an ortho on the roofs of a city's models */
  drape?: Drape | undefined;
  /** A clip of its animations played (`setAnimation`); none: the model at rest */
  animation?: ModelAnimation | undefined;
}

/** The numbers of instances for the engine: longitude, latitude, altitude, heading, pitch, roll, scale */
const instanceNumbers = (instances: readonly ModelInstance[]): Float64Array => {
  const out = new Float64Array(instances.length * 7);

  instances.forEach(({ lonLat, path, altitude = 0, heading = 0, pitch = 0, roll = 0, scale = 1 }, i) => {
    const [lon, lat] = lonLat ?? path?.points[0] ?? [Number.NaN, Number.NaN];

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
      moving.flatMap(({ path }) => path.points.flatMap(([lon, lat, altitude = 0]) => [lon, lat, altitude])),
    ),
    lengths: Uint32Array.from(moving.map(({ path }) => Math.min(path.points.length, path.times.length))),
  };
};

/** @internal The instances as the engine takes them: seven numbers each, and their paths */
export const modelNumbers = (instances: readonly ModelInstance[]) => ({
  instances: instanceNumbers(instances),
  ...pathNumbers(instances),
});

/** A glTF model drawn at positions, in one instanced draw; `pickFeature` gives the instance's index */
export class ModelLayer extends Layer {
  private readonly url: string;
  /** The `blob:` URL of the page's bytes, revoked once the layer is gone */
  private readonly blob: string | undefined;
  private instances: Float64Array;
  /** Its glow at night (`setGlow`) */
  private glow: { from: number; color: string } | undefined;
  /** Its feature highlighted (`setHighlight`) */
  private highlight: { feature: number; color: string } | undefined;
  private ground: boolean;
  /** The raster layer draped on it (`setDrape`) */
  private drape: Drape | undefined;
  /** The clip played (`setAnimation`), and how far into it (seconds) on the page's time */
  private animation: ModelAnimation | undefined;
  private played = 0;
  /** The page's animation frame playing it, and the last one's time */
  private frame = 0;
  private last: number | undefined;

  /** @internal */
  constructor(map: LayerHost, options: ModelOptions) {
    super(map);

    const { url, data } = options;

    if (data) {
      this.blob = URL.createObjectURL(new Blob([data], { type: 'model/gltf-binary' }));
      this.url = this.blob;
    } else if (url) {
      // Against the page: the decoding workers fetch it, and a relative URL would be theirs
      const base = typeof document === 'undefined' ? undefined : document.baseURI;

      this.url = base ? new URL(url, base).href : url;
    } else {
      throw new Error('isard: a model needs a url or data');
    }
    this.instances = instanceNumbers(options.instances);
    this.paths = pathNumbers(options.instances);
    this.ground = options.altitudeReference !== 'sea';
    this.drape = options.drape;
    this.animation = options.animation;
    this.whenRemoved.push(map.clock.watch((time) => this.timeChanged(time)));
    this.playOnPage();
  }

  /** The instances' paths, as the engine takes them */
  private paths: ReturnType<typeof pathNumbers>;

  /** The map's time changed: the instances on paths placed then, a clip following the clock played there */
  private timeChanged(time: number): void {
    if (this.id < 0) return;
    if (this.paths.indices.length > 0) this.map.engine.setModelTime(this.id, time);
    if (this.animation?.clock) this.sendAnimation(this.map.engine, this.id);
  }

  /** Plays a clip of the model's animations (`ModelAnimation`), from its start; none: the model at rest */
  setAnimation(animation: ModelAnimation | undefined): void {
    this.animation = animation;
    this.played = 0;
    this.playOnPage();
    if (this.id >= 0) this.sendAnimation(this.map.engine, this.id);
  }

  /** A clip on the page's time played: a step each animation frame, by the time since the last (none at the map's
   * time, or still: the loop stopped) */
  private playOnPage(): void {
    cancelAnimationFrame(this.frame);
    this.frame = 0;
    this.last = undefined;
    if (!this.animation || this.animation.clock || this.animation.speed === 0) return;

    const tick = (now: number) => {
      // Off the map's beat (`targetFrameRate`): played on from the last step in the next frame drawn
      if (!this.map.frameDue(now)) {
        this.frame = requestAnimationFrame(tick);

        return;
      }
      this.played += this.last === undefined ? 0 : ((now - this.last) / 1000) * (this.animation?.speed ?? 1);
      this.last = now;
      if (this.id >= 0) this.sendAnimation(this.map.engine, this.id);
      this.frame = requestAnimationFrame(tick);
    };

    this.frame = requestAnimationFrame(tick);
  }

  private sendAnimation(engine: Engine, id: number): void {
    const { animation } = this;
    const seconds = animation?.clock ? (this.map.clock.time / 1000) * (animation.speed ?? 1) : this.played;

    // A clip by its name, '' its first; undefined: the model at rest
    engine.setModelAnimation(id, animation ? (animation.clip ?? '') : undefined, seconds);
  }

  private sendPaths(engine: Engine, id: number): void {
    const { indices, times, points, lengths } = this.paths;

    if (indices.length === 0) return;
    engine.setModelPaths(id, indices, times, points, lengths);
    engine.setModelTime(id, this.map.clock.time);
  }

  /** Where instance `index` stands now (on its path at the map's time): its longitude and latitude, its altitude and
   * heading; undefined for none (a camera following a vehicle: `setCamera` from it at each `'time'` event) */
  position(index: number): { lonLat: LonLat; altitude: number; heading: number } | undefined {
    const at = this.id < 0 ? undefined : this.map.engine.modelInstance(this.id, index);
    const [lon, lat, altitude, heading] = at ?? [];

    if (lon === undefined || lat === undefined || altitude === undefined || heading === undefined) return undefined;

    return { lonLat: [lon, lat], altitude, heading };
  }

  /** Replaces the instances (and what their altitudes are above, kept if not given) */
  setInstances(instances: readonly ModelInstance[], altitudeReference?: 'ground' | 'sea'): void {
    this.instances = instanceNumbers(instances);
    this.paths = pathNumbers(instances);
    if (altitudeReference) this.ground = altitudeReference === 'ground';
    // Kept for its creation in a new engine (the GPU lost and given back), none while it has no id
    if (this.id < 0) return;
    this.map.engine.setModelInstances(this.id, this.instances, this.ground);
    this.sendPaths(this.map.engine, this.id);
    this.map.requestRender();
  }

  /** Lights at night the part of the model from `from` metres above its foot (a street lamp's head) in a CSS color;
   * none without a color */
  setGlow(from: number, color?: string): void {
    this.glow = color === undefined ? undefined : { from, color };
    if (this.id < 0) return;
    this.sendGlow(this.map.engine, this.id);
    this.map.requestRender();
  }

  /** Highlights a feature of the model (an IFC model's element, `hit.index` of a pick) in a CSS color (amber by
   * default); none without a feature */
  setHighlight(feature?: number, color = '#ffb000'): void {
    this.highlight = feature === undefined ? undefined : { feature, color };
    if (this.id < 0) return;
    this.sendHighlight(this.map.engine, this.id);
    this.map.requestRender();
  }

  /** A raster layer draped on its faces looking up by default (see `Drape`); undefined: none */
  setDrape(drape: Drape | undefined): void {
    this.drape = drape;
    if (this.id < 0) return;
    sendDrape(this.map.engine, this.id, drape);
    this.map.requestRender();
  }

  private sendHighlight(engine: Engine, id: number): void {
    const [r = 0, g = 0, b = 0] = this.highlight ? parseColor(this.highlight.color) : [];

    engine.setModelHighlight(id, this.highlight ? this.highlight.feature : Number.NaN, r, g, b);
  }

  private sendGlow(engine: Engine, id: number): void {
    const [r = 0, g = 0, b = 0] = this.glow ? parseColor(this.glow.color) : [];

    engine.setModelGlow(id, this.glow ? this.glow.from : Number.NaN, r, g, b);
  }

  /** @internal The instances as the engine takes them (`instanceNumbers`: seven numbers each), above the ground */
  setInstanceNumbers(numbers: Float64Array): void {
    this.instances = numbers;
    this.paths = pathNumbers([]);
    this.ground = true;
    if (this.id < 0) return;
    this.map.engine.setModelInstances(this.id, this.instances, this.ground);
    this.map.requestRender();
  }

  override remove(): void {
    super.remove();
    this.dispose();
  }

  /** @internal Removed or its map destroyed: its animation's loop stopped, its blob let go */
  override dispose(): void {
    cancelAnimationFrame(this.frame);
    this.frame = 0;
    if (this.blob) URL.revokeObjectURL(this.blob);
  }

  /** @internal */
  protected create(engine: Engine): number {
    const id = engine.addModels(this.url, this.instances, this.ground);

    this.sendPaths(engine, id);

    if (this.glow) this.sendGlow(engine, id);
    if (this.highlight) this.sendHighlight(engine, id);
    if (this.animation) this.sendAnimation(engine, id);
    // A raster created before (on a new engine, the map relinks once every layer is there)
    sendDrape(engine, id, this.drape);

    return id;
  }

  /** @internal On a new engine, the raster may come after the models: draped once both are there */
  override relink(engine: Engine): void {
    sendDrape(engine, this.id, this.drape);
  }
}
