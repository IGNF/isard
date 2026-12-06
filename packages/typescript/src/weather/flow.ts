/**
 * Flow layers: particles carried by a field of velocities (a wind's east and north components on a grid of longitudes
 * and latitudes, m/s), their trails drawn on the globe and the relief and animated, colored by speed: wind maps,
 * currents. The engine moves them (`stepFlow`), one step per animation frame while the layer plays.
 */

import { Layer } from '../layers/layers.ts';
import { stepsAround } from '../map/module.api.ts';
import type { LayerHost, Placement } from '../types.ts';
import { parseColor, type Ramp } from '../util/color.ts';
import { fetchOk } from '../util/fetch.ts';
import type { Engine } from '../wasm/isard_webgpu.js';

/**
 * A field of velocities: `width` × `height` points, from west to east and from north to south (row after row), the
 * east (`u`) and north (`v`) components at each (m/s; not a number: none there), the corner points at `bounds` (west,
 * south, east, north, degrees). A last column one step short of 360° goes round the world (a global model's grid)
 */
export interface FlowField {
  width: number;
  height: number;
  u: Float32Array | readonly number[];
  v: Float32Array | readonly number[];
  bounds: [west: number, south: number, east: number, north: number];
}

export interface FlowStyle {
  /** The colors of the speeds (m/s), linear between them, up to 8 (default from calm blue to storm red) */
  colors: Ramp;
  /** Width of a trail, CSS pixels (default 1.5) */
  width: number;
  /** 0 to 1 (default 0.9) */
  opacity: number;
  /** Metres over the ground (default 0) */
  height: number;
  /** Speed on screen: pixels a second for 10 m/s, whatever the zoom (default 60) */
  speed: number;
  /** Particles moving for each 100 × 100 CSS pixels of the view, the screen as dense at any zoom (default 60; at most
   * `particles`) */
  density: number;
}

/** A field at a time: one of a model's hours */
export interface TimedField {
  time: Date | number;
  field: FlowField;
}

export interface FlowOptions extends Partial<FlowStyle>, Placement {
  /** The field; or `fields`, at their times, mixed at `time` */
  field?: FlowField;
  /** Fields at their times, on one grid (a model's hours): the layer's field at `time` the mix of the two around it */
  fields?: readonly TimedField[];
  /** The time the fields are mixed at (default the first one's) */
  time?: Date | number;
  /** The fields mixed at the map's time (`GeoMap.setTime`, `play`), following it, rather than at `time` */
  clock?: boolean;
  /** Particles moving, rounded up to a multiple of 4096 (default 16384) */
  particles?: number;
  /** Positions of a trail, one each 60th of a second (default 24): longer trails, more to draw */
  trail?: number;
  /** Moving from the start (default true); `play`, `pause` and `step` after */
  playing?: boolean;
}

/** Wind speeds (m/s) from calm to storm */
const COLORS: Ramp = [
  [0, '#3a6fb0'],
  [4, '#4fa3c7'],
  [8, '#7fc79a'],
  [12, '#d6e27a'],
  [16, '#f6c14e'],
  [22, '#ef7d3c'],
  [30, '#d2374a'],
  [40, '#8e1f5c'],
];

export class FlowLayer extends Layer {
  /** The fields by time (one at time 0 for a single field), the time shown, the two sent to the engine */
  private fields: { time: number; field: FlowField }[];
  /** The fields' times, as the map module reads a series of steps, and the last pair of fields it gave: the times
   * between which it holds, so that the map module is asked again only when the time leaves them (a frame of a time
   * that plays rarely does) */
  private times: Float64Array;
  private pair: { from: number; to: number; before: number; after: number } | undefined;
  private time: number;
  /** Or two fields mixed by weights of any value (the flows of a wind of 1 m/s towards the east and the north: a
   * wind's `u` and `v` as weights), set by `streetWind` */
  private basis: { east: FlowField; north: FlowField; weights: [number, number] } | undefined;
  private sent: [FlowField, FlowField | undefined] | undefined;
  private style: FlowStyle;
  private readonly particles: number;
  private readonly trail: number;
  #playing: boolean;
  /** The animation frame asked for, and the time of the last step (ms) */
  private frame = 0;
  private last: number | undefined;

  /** @internal */
  constructor(map: LayerHost, options: FlowOptions) {
    super(map);
    this.fields = timed(options);
    this.times = Float64Array.from(this.fields, (f) => f.time);
    this.time = options.time === undefined ? (this.fields[0]?.time ?? 0) : Number(options.time);
    this.particles = options.particles ?? 16384;
    this.trail = options.trail ?? 24;
    this.style = {
      colors: options.colors ?? COLORS,
      width: options.width ?? 1.5,
      opacity: options.opacity ?? 0.9,
      height: options.height ?? 0,
      speed: options.speed ?? 60,
      density: options.density ?? 60,
    };
    this.#playing = options.playing ?? true;
    if (this.#playing) this.loop();
    if (options.clock) {
      this.time = map.clock.time;
      this.whenRemoved.push(map.clock.watch((now) => this.setTime(now)));
    }
  }

  /** Whether the particles move */
  get playing(): boolean {
    return this.#playing;
  }

  /** The particles move, a step each animation frame */
  play(): void {
    if (this.#playing) return;
    this.#playing = true;
    this.last = undefined;
    this.loop();
  }

  /** The particles stop where they are (the map no longer drawn for them) */
  pause(): void {
    this.#playing = false;
    cancelAnimationFrame(this.frame);
    this.frame = 0;
  }

  /** Moving or not (`play`, `pause`) */
  setPlaying(playing: boolean): void {
    if (playing) this.play();
    else this.pause();
  }

  /** Moves the particles by `seconds` of the page's time, at once (a still image after so many steps; paused); the map
   * drawn again only if they moved (none in view, or no field yet: the map stays idle) */
  step(seconds = 1 / 60): void {
    if (this.id < 0) return;
    if (this.map.engine.stepFlow(this.id, seconds)) this.map.requestRender();
  }

  /** A new field (on another grid, the trails start again) */
  setField(field: FlowField): void {
    this.setFields([{ time: 0, field }], 0);
  }

  /** New fields at their times (a model's hours), mixed at `time` (default the one shown) */
  setFields(fields: readonly TimedField[], time?: Date | number): void {
    this.fields = timed({ fields });
    this.times = Float64Array.from(this.fields, (f) => f.time);
    this.pair = undefined;
    this.basis = undefined;
    if (time !== undefined) this.time = Number(time);
    this.sent = undefined;
    if (this.id >= 0) this.sendField(this.map.engine, this.id);
    this.map.requestRender();
  }

  /** The time the fields are mixed at: between two of the model's hours, the field goes linearly from one to the
   * other (before the first and after the last, theirs); the particles go on */
  setTime(time: Date | number): void {
    this.time = Number(time);
    if (this.id >= 0) this.sendField(this.map.engine, this.id);
    this.map.requestRender();
  }

  /** @internal Two fields on one grid mixed by `weights` of any value: `weights[0]` times `east` plus `weights[1]`
   * times `north` (the particles go on while the grid stays) */
  setBasis(east: FlowField, north: FlowField, weights: [number, number]): void {
    this.basis = { east, north, weights };
    if (this.id >= 0) this.sendField(this.map.engine, this.id);
    this.map.requestRender();
  }

  /** @internal New weights of the basis: two numbers sent, nothing else */
  setWeights(weights: [number, number]): void {
    if (!this.basis) return;
    this.basis.weights = weights;
    if (this.id >= 0) this.map.engine.setFlowWeights(this.id, weights[0], weights[1]);
    this.map.requestRender();
  }

  setStyle(style: Partial<FlowStyle>): void {
    this.style = { ...this.style, ...style };
    if (this.id >= 0) this.sendStyle(this.map.engine, this.id);
    this.map.requestRender();
  }

  /** One step an animation frame while it plays, by the time since the last */
  private loop(): void {
    const tick = (now: number) => {
      if (!this.#playing) return;
      // Off the map's beat (`targetFrameRate`): one longer step in the next frame drawn
      if (!this.map.frameDue(now)) {
        this.frame = requestAnimationFrame(tick);

        return;
      }

      const seconds = this.last === undefined ? 1 / 60 : (now - this.last) / 1000;

      this.last = now;
      this.step(seconds);
      this.frame = requestAnimationFrame(tick);
    };

    cancelAnimationFrame(this.frame);
    this.frame = requestAnimationFrame(tick);
  }

  /** The two fields around the time and how far between them (or the basis and its weights), the fields sent only
   * when they change: the next hour reached, it becomes the field on the engine, only the one after it sent */
  private sendField(engine: Engine, id: number): void {
    const { basis } = this;

    if (basis) {
      this.sendPair(engine, id, basis.east, basis.north);
      engine.setFlowWeights(id, basis.weights[0], basis.weights[1]);

      return;
    }

    const { fields, time } = this;
    const { before, after } = this.pairAt(time);
    const [a, b] = [fields[before], fields[after]];

    if (!a) return;
    this.sendPair(engine, id, a.field, b?.field);
    engine.setFlowBlend(id, b ? (time - a.time) / (b.time - a.time) : 0);
  }

  /** The indexes of the fields around `time` (-1 for none), read from the map module only when `time` is out of the
   * times of the last pair */
  private pairAt(time: number): { before: number; after: number } {
    const { times, pair } = this;

    if (pair && time >= pair.from && time < pair.to) return pair;

    const [before = -1, after = -1] = stepsAround(times, time);
    const first = times[before] ?? Number.NaN;
    // Before the first time only it is given: the pair holds up to it; after the last time, from it on
    const to = first > time ? first : (times[after] ?? Number.POSITIVE_INFINITY);

    this.pair = { from: first <= time ? first : Number.NEGATIVE_INFINITY, to, before, after };

    return this.pair;
  }

  /** A field and the second one on the engine, each sent only if it changed */
  private sendPair(engine: Engine, id: number, field: FlowField, next: FlowField | undefined): void {
    const [was, wasNext] = this.sent ?? [];

    if (was === field && wasNext === next) return;
    if (wasNext === field) {
      engine.promoteFlowNext(id);
    } else {
      const { width, height, u, v, bounds } = field;

      engine.setFlowField(id, width, height, floats(u), floats(v), Float64Array.from(bounds));
    }
    engine.setFlowNext(id, floats(next?.u ?? []), floats(next?.v ?? []));
    this.sent = [field, next];
  }

  private sendStyle(engine: Engine, id: number): void {
    const { colors, width, opacity, height, speed, density } = this.style;
    const stops = colors.slice(0, 8);

    engine.setFlowStyle(
      id,
      Float32Array.from(stops, ([s]) => s),
      Float32Array.from(stops.flatMap(([, c]) => parseColor(c))),
      width,
      opacity,
      height,
      speed,
      density,
    );
  }

  /** @internal */
  protected create(engine: Engine): number {
    const id = engine.addFlow(this.particles, this.trail);

    // A new engine: everything sent again
    this.sent = undefined;
    this.sendField(engine, id);
    this.sendStyle(engine, id);

    return id;
  }

  override remove(): void {
    super.remove();
    this.dispose();
  }

  /** @internal */
  override dispose(): void {
    this.pause();
  }
}

/** Components as the engine takes them: a `Float32Array` as it is (copied once, into the engine), else converted */
const floats = (a: Float32Array | readonly number[]): Float32Array =>
  a instanceof Float32Array ? a : Float32Array.from(a);

/** The fields of the options by time: `fields` sorted, or `field` alone (at time 0) */
const timed = ({ field, fields }: Pick<FlowOptions, 'field' | 'fields'>): { time: number; field: FlowField }[] => {
  if (fields?.length)
    return fields.map((f) => ({ time: Number(f.time), field: f.field })).sort((a, b) => a.time - b.time);
  if (field) return [{ time: 0, field }];
  throw new Error('isard: a flow layer needs a field or fields');
};

/**
 * A field from an image (PNG, as wind maps ship them): the east component in red, the north in green, each scaled
 * from 0-255 to its range (`u`, `v`, m/s), none where the image is transparent; its pixels the grid's points over
 * `bounds`
 */
export const flowFieldFromImage = async (
  url: string | URL,
  options: { bounds: FlowField['bounds']; u: [min: number, max: number]; v: [min: number, max: number] },
  init?: RequestInit,
): Promise<FlowField> => {
  const [field] = await flowFieldsFromImage(url, { ...options, count: 1 }, init);

  if (!field) throw new Error(`isard: ${String(url)}: no field`);

  return field;
};

/**
 * The fields of an image holding `count` of them one under the other (a model's hours, the first at the top), each
 * read as `flowFieldFromImage` reads one
 */
export const flowFieldsFromImage = async (
  url: string | URL,
  options: {
    bounds: FlowField['bounds'];
    u: [min: number, max: number];
    v: [min: number, max: number];
    count: number;
  },
  init?: RequestInit,
): Promise<FlowField[]> => {
  const response = await fetchOk(url, init);

  const bitmap = await createImageBitmap(await response.blob(), { colorSpaceConversion: 'none' });
  const { width, height } = bitmap;
  const canvas = new OffscreenCanvas(width, height);
  const g = canvas.getContext('2d', { willReadFrequently: true });

  if (!g) throw new Error('isard: no 2D canvas to read the field');
  g.drawImage(bitmap, 0, 0);
  bitmap.close();

  const { data } = g.getImageData(0, 0, width, height);
  const [u0, u1] = options.u;
  const [v0, v1] = options.v;
  const count = Math.max(1, Math.floor(options.count));
  const rows = Math.floor(height / count);

  return Array.from({ length: count }, (_, k) => {
    const u = new Float32Array(width * rows);
    const v = new Float32Array(width * rows);
    const first = k * rows * width;

    for (let i = 0; i < width * rows; i++) {
      const at = (first + i) * 4;
      const none = (data[at + 3] ?? 0) < 128;

      u[i] = none ? Number.NaN : u0 + ((data[at] ?? 0) / 255) * (u1 - u0);
      v[i] = none ? Number.NaN : v0 + ((data[at + 1] ?? 0) / 255) * (v1 - v0);
    }

    return { width, height: rows, u, v, bounds: options.bounds };
  });
};
