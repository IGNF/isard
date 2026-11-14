/** A 3D Tiles tileset as a layer: its style, its features picked */

import { rgb } from '../settings.ts';
import type { Drape, FeatureColor, FeatureTime, FitBox, LayerHost, Tiles3dStyle } from '../types.ts';
import { parseColor } from '../util/color.ts';
import { spansOf, standsAt } from '../util/feature-time.ts';
import type { Engine, Tiles3dStats } from '../wasm/isard_webgpu.js';
import type { Feature } from './features.ts';
import { Layer } from './layers.ts';
import { sendDrape } from './raster.ts';

/** The color of a feature hidden, not standing at the map's time (its alpha 1/255, as the engine reads it) */
const HIDDEN = [0, 0, 0, 1];

/**
 * The engine's colors of a tile's features from a `featureColor` and a `time`: RGBA bytes for each (alpha 0: the
 * layer's color; alpha 1: hidden, not standing at `now()`), the CSS colors parsed once each. The dates its features
 * start or end at are told to `dates`
 */
const featureColors = (
  color: FeatureColor | undefined,
  time: FeatureTime | undefined,
  now: () => number,
  dates: (spans: Float64Array) => void,
) => {
  const parsed = new Map<string, number[]>();
  const bytesOf = (css: string) => {
    const known = parsed.get(css);

    if (known) return known;

    const [r, g, b] = parseColor(css);
    const made = [r, g, b].map((c) => Math.round(c * 255)).concat(255);

    parsed.set(css, made);

    return made;
  };

  return (properties: Record<string, unknown>[] | undefined, count: number): Uint8Array => {
    const rgba = new Uint8Array(count * 4);
    const all = Array.from({ length: count }, (_, i) => properties?.[i] ?? {});

    if (color)
      all.forEach((p, i) => {
        const css = color(p, i);

        if (css) rgba.set(bytesOf(css), i * 4);
      });
    if (time) {
      const spans = spansOf(all, time);
      const at = now();

      dates(spans);
      all.forEach((_, i) => {
        if (!standsAt(spans, i, at)) rgba.set(HIDDEN, i * 4);
      });
    }

    return rgba;
  };
};

/** Textured meshes in 3D Tiles */
export class Tiles3dLayer extends Layer {
  /** @internal */
  constructor(
    map: LayerHost,
    private readonly url: string,
    private readonly geoid: boolean,
    private style: Tiles3dStyle,
    private facades = false,
    private drape: Drape | undefined = undefined,
    private readonly compressTextures = true,
  ) {
    super(map);
    this.whenRemoved.push(map.clock.watch((now) => this.timeChanged(now)));
  }

  /** The dates the features seen so far start or end at (`style.time`), and the time the colors were made at */
  #dates = new Set<number>();
  #colored = Number.NaN;

  /** The map's time changed: the tiles' colors made again when it crossed a date of their features */
  private timeChanged(now: number): void {
    if (!this.style.time || this.id < 0) return;

    const [lo, hi] = [Math.min(this.#colored, now), Math.max(this.#colored, now)];
    // A feature starts at a date between the two times (included at the later), or ends there
    const crossed = Number.isNaN(this.#colored) || [...this.#dates].some((d) => lo < d && d <= hi);

    if (!crossed) return;
    this.applyFeatureColor(this.map.engine, this.id);
    this.map.requestRender();
  }

  /** The box loaded to its finest tiles (`refine`): west, south, east, north, bottom, top */
  private focus: number[] = [];

  /**
   * Loads the tiles meeting a box to their finest level, before the others and whether the box is in view or not (a
   * feature framed to be found in them: its finest geometry, its ID); resolved once they are all there. The box stays
   * so until another one, or `refine(undefined)`. `box`: as `fitBounds` takes it, altitudes in metres above the
   * ellipsoid; `timeout` (ms, default 30 s): rejected past it
   */
  async refine(box: FitBox | FitBox['bounds'] | undefined, { timeout = 30_000 } = {}): Promise<void> {
    const { bounds, bottom = -1e4, top = 1e4 } = !box || Array.isArray(box) ? { bounds: box } : box;

    this.focus = bounds ? [...bounds, Math.min(bottom, top), Math.max(bottom, top)] : [];
    if (this.id >= 0) this.map.engine.setTiles3dFocus(this.id, Float64Array.from(this.focus));
    this.map.requestRender();
    if (!bounds) return;

    const focus = this.focus;
    const until = performance.now() + timeout;

    // Its tiles counted by the frames drawn with the box (undefined before), the box still this one
    while (this.focus === focus) {
      const pending = this.id < 0 ? undefined : this.map.engine.tiles3dFocusPending(this.id);

      if (pending === 0) return;
      if (performance.now() >= until) throw new Error("isard: the box's tiles were not loaded in time");
      this.map.requestRender();
      await new Promise((resolve) => setTimeout(resolve, 100));
    }
  }

  /** The box of its root tile, once its tileset is read: about the root's bounding sphere, as `fitBounds` takes it (a
   * tileset of any URL framed: `map.fitBounds(await layer.bounds())`); rejected after `timeout` milliseconds (a tileset
   * that cannot be read) */
  async bounds({ timeout = 30_000 } = {}): Promise<FitBox> {
    const until = performance.now() + timeout;

    for (;;) {
      if (this.removed) throw new Error('isard: the layer was removed');

      const box = this.id < 0 ? undefined : this.map.engine.tiles3dBounds(this.id);

      if (box) {
        const [west = 0, south = 0, east = 0, north = 0, bottom = 0, top = 0] = box;

        return { bounds: [west, south, east, north], bottom, top };
      }
      if (performance.now() >= until) throw new Error('isard: the tileset was not read in time');
      this.map.requestRender();
      await new Promise((resolve) => setTimeout(resolve, 100));
    }
  }

  /** Whether the walls of its untextured meshes (buildings without their photos, as the IGN's Bâtiments 3D) show
   * windows, as the vector tiles' buildings do: glass by day, some lit at night. Their faces near vertical are walls,
   * bays of 3 metres along them and floors of 3.2 metres from the ellipsoid (a mesh tells neither foot nor top) */
  setFacades(facades: boolean): void {
    this.facades = facades;
    // Kept for its creation in a new engine (the GPU lost and given back), none while it has no id
    if (this.id < 0) return;
    this.map.engine.setTiles3dFacades(this.id, facades);
    this.map.requestRender();
  }

  /** A raster layer draped on its meshes, its roofs by default (see `Drape`); undefined: none */
  setDrape(drape: Drape | undefined): void {
    this.drape = drape;
    // Kept for its creation in a new engine (the GPU lost and given back), none while it has no id
    if (this.id < 0) return;
    sendDrape(this.map.engine, this.id, drape);
    this.map.requestRender();
  }

  setStyle(style: Partial<Tiles3dStyle>): void {
    this.style = { ...this.style, ...style };
    // Kept for its creation in a new engine (the GPU lost and given back), none while it has no id
    if (this.id < 0) return;
    this.applyStyle(this.map.engine, this.id);
    // The features colored again only when their function or time changed: every tile asks for its colors then
    if ('featureColor' in style || 'time' in style) this.applyFeatureColor(this.map.engine, this.id);
    this.map.requestRender();
  }

  /** @internal The feature picked (`pickFeature`, 'hoverfeature'): the properties of its feature in the tile
   * (`EXT_structural_metadata`, a b3dm batch table), none for a mesh without features; its index in the tile as id */
  featureAt(index: number): Feature<Record<string, unknown>> | undefined {
    if (this.id < 0) return undefined;

    const hit = this.map.engine.tiles3dFeature(this.id, index);

    if (!hit) return undefined;

    const [properties, feature] = hit;

    return { type: 'Feature', id: feature, properties: properties ?? {}, geometry: null };
  }

  /**
   * The first feature of the tiles drawn whose properties `matches` takes (its ID, its attributes), the finest tiles
   * first: a feature framed and loaded (`fitBounds`, `refine`) found in them, to show or color (`featureColor`);
   * undefined if none drawn has it
   */
  find(matches: (properties: Record<string, unknown>) => boolean): Feature<Record<string, unknown>> | undefined {
    if (this.id < 0) return undefined;

    const hit = this.map.engine.tiles3dFind(this.id, matches);

    if (!hit) return undefined;

    const [properties, feature] = hit;

    return { type: 'Feature', id: feature, properties, geometry: null };
  }

  /** Loading counters; undefined once the layer is removed, and while the map waits for a new engine (the GPU lost) */
  stats(): Tiles3dStats | undefined {
    return this.id < 0 ? undefined : this.map.engine.tiles3dStats(this.id);
  }

  /** @internal */
  protected create(engine: Engine): number {
    const id = engine.addTiles3d(this.url, this.style.maxScreenSpaceError * this.map.quality.errorScale, this.geoid);

    this.applyStyle(engine, id);
    this.applyFeatureColor(engine, id);
    engine.setTiles3dFacades(id, this.facades);
    engine.setTiles3dCompressTextures(id, this.compressTextures);
    engine.setTiles3dFocus(id, Float64Array.from(this.focus));
    // A raster created before (on a new engine, the map relinks once every layer is there)
    sendDrape(engine, id, this.drape);

    return id;
  }

  /** @internal On a new engine, the raster may come after the tiles: draped once both are there */
  override relink(engine: Engine): void {
    sendDrape(engine, this.id, this.drape);
  }

  /** @internal */
  override qualityChanged(): void {
    if (this.id >= 0) this.applyStyle(this.map.engine, this.id);
  }

  private applyStyle(engine: Engine, id: number): void {
    const { maxScreenSpaceError, opacity, pointSize, color } = this.style;
    // Coarser far away at a lower quality
    const error = maxScreenSpaceError * this.map.quality.errorScale;

    engine.setTiles3dStyle(id, error, opacity, pointSize, new Float32Array(color ? rgb(color) : []));
  }

  private applyFeatureColor(engine: Engine, id: number): void {
    const { featureColor, time } = this.style;
    const now = this.map.clock.time;
    const remember = (spans: Float64Array) => {
      spans.forEach((d) => {
        if (Number.isFinite(d)) this.#dates.add(d);
      });
    };

    this.#colored = now;
    engine.setTiles3dFeatureColors(
      id,
      featureColor || time ? featureColors(featureColor, time, () => now, remember) : null,
    );
  }
}
