/**
 * Flow layers: particles carried by a field of velocities (a wind's east and north components on a grid of longitudes
 * and latitudes, m/s), their trails drawn on the globe and the relief and animated, colored by speed: wind maps,
 * currents. The engine moves them (`stepFlow`), one step per animation frame while the layer plays.
 */

import type { LayerHost } from '../types.ts';
import type { Engine } from '../wasm/isard.js';
import { parseColor, type Ramp } from './features.ts';
import { Layer } from './layers.ts';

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

export interface FlowOptions extends Partial<FlowStyle> {
  field: FlowField;
  /** Particles moving, rounded up to a multiple of 4096 (default 16384) */
  particles?: number;
  /** Positions of a trail, one each 60th of a second (default 24): longer trails, more to draw */
  trail?: number;
  /** Moving from the start (default true); `play`, `pause` and `step` after */
  playing?: boolean;
  before?: Layer;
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
  private field: FlowField;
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
    this.field = options.field;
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

  /** Moves the particles by `seconds` of the page's time, at once (a still image after so many steps; paused) */
  step(seconds = 1 / 60): void {
    if (this.id < 0) return;
    this.map.engine.stepFlow(this.id, seconds);
    this.map.requestRender();
  }

  /** A new field: the trails start again */
  setField(field: FlowField): void {
    this.field = field;
    if (this.id >= 0) this.sendField(this.map.engine, this.id);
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

      const seconds = this.last === undefined ? 1 / 60 : (now - this.last) / 1000;

      this.last = now;
      this.step(seconds);
      this.frame = requestAnimationFrame(tick);
    };

    cancelAnimationFrame(this.frame);
    this.frame = requestAnimationFrame(tick);
  }

  private sendField(engine: Engine, id: number): void {
    const { width, height, u, v, bounds } = this.field;

    engine.setFlowField(id, width, height, Float32Array.from(u), Float32Array.from(v), Float64Array.from(bounds));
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
  const response = await fetch(url, init);

  if (!response.ok) throw new Error(`isard: ${String(url)}: ${response.status}`);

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
  const u = new Float32Array(width * height);
  const v = new Float32Array(width * height);

  for (let i = 0; i < width * height; i++) {
    const none = (data[i * 4 + 3] ?? 0) < 128;

    u[i] = none ? Number.NaN : u0 + ((data[i * 4] ?? 0) / 255) * (u1 - u0);
    v[i] = none ? Number.NaN : v0 + ((data[i * 4 + 1] ?? 0) / 255) * (v1 - v0);
  }

  return { width, height, u, v, bounds: options.bounds };
};
