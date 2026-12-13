/**
 * The 3D Tiles layer's base, under its class generated from the Rust declaration (`city/tiles3d.api.ts`): its error
 * scaled by the map's quality, its features' colors at the map's time; and the converters of its settings and of the
 * engine's answers.
 */

import type { Feature } from '../data/features.ts';
import { Layer } from '../layers/layers.ts';
import { rgb } from '../settings.ts';
import type { Tiles3dStyle } from '../types.api.ts';
import type { FeatureColor, FeatureTime, FitBox, LayerHost } from '../types.ts';
import { parseColor } from '../util/color.ts';
import { spansOf, standsAt } from '../util/feature-time.ts';
import type { Engine } from '../wasm/isard_webgpu.js';
import type { SplatsOptions, Tiles3dOptions } from './tiles3d.api.ts';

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

/** What the features' colors were last made from, in which engine */
interface Colored {
  engine: Engine;
  featureColor: FeatureColor | undefined;
  time: FeatureTime | undefined;
}

/** For `map.addSplats`: the layer's URL is a file of splats placed so, not a tileset */
interface PlacedSplats {
  splats?: SplatsOptions;
}

/** @internal `map.addSplats`' options as a 3D Tiles layer's: the file's URL and opacity, its placement */
export const splatsOptions = (options: SplatsOptions): Tiles3dOptions & PlacedSplats => ({
  url: options.url,
  opacity: options.opacity,
  splats: options,
});

/** The 3D Tiles layer's base: what its generated class sends with what the layer knows besides its settings */
export abstract class Tiles3dLayerBase extends Layer {
  /** The dates the features seen so far start or end at (`style.time`), and the time the colors were made at */
  #dates = new Set<number>();
  #coloredAt = Number.NaN;
  #colored: Colored | undefined;

  /** @internal */
  constructor(
    map: LayerHost,
    private readonly options: Tiles3dOptions & PlacedSplats,
  ) {
    super(map);
    this.whenRemoved.push(map.clock.watch((now) => this.timeChanged(now)));
  }

  abstract getStyle(): Tiles3dStyle;

  /** @internal What the engine's `addTiles3d` takes: its URL absolute against the page (the decoding workers resolve
   * its tiles' URIs against it, elsewhere than the page), its error scaled by the map's quality, and for a file of
   * splats its placement as JSON (the engine makes its tileset of one tile) */
  protected engineValues() {
    const { url, geoid, compressTextures, splats } = this.options;
    const base = typeof document === 'undefined' ? undefined : document.baseURI;
    const placement = splats && {
      position: splats.position,
      heading: splats.heading,
      scale: splats.scale,
      up: splats.up,
      radius: splats.radius,
    };

    return {
      url: URL.canParse(url, base) ? new URL(url, base).href : url,
      maxError: this.getStyle().maxScreenSpaceError * this.map.quality.errorScale,
      geoid,
      compressTextures,
      splats: placement && JSON.stringify(placement),
    };
  }

  /** @internal Its style sent to layer `id` of `engine`: its error coarser far away at a lower quality; its features
   * colored again only when their function or time changed, or in a new engine */
  protected sendStyle(engine: Engine, id: number, style: Tiles3dStyle): void {
    const { maxScreenSpaceError, opacity, pointSize, color, featureColor, time } = style;
    const error = maxScreenSpaceError * this.map.quality.errorScale;
    const colored = this.#colored;

    engine.setTiles3dStyle(id, error, opacity, pointSize, new Float32Array(color ? rgb(color) : []));
    if (colored?.engine === engine && colored.featureColor === featureColor && colored.time === time) return;
    this.sendFeatureColors(engine, id);
  }

  /** @internal */
  override qualityChanged(): void {
    if (this.id >= 0) this.sendStyle(this.map.engine, this.id, this.getStyle());
  }

  /** The map's time changed: the tiles' colors made again when it crossed a date of their features */
  private timeChanged(now: number): void {
    if (this.id < 0 || !this.getStyle().time) return;

    const [lo, hi] = [Math.min(this.#coloredAt, now), Math.max(this.#coloredAt, now)];
    // A feature starts at a date between the two times (included at the later), or ends there
    const crossed = Number.isNaN(this.#coloredAt) || [...this.#dates].some((d) => lo < d && d <= hi);

    if (!crossed) return;
    this.sendFeatureColors(this.map.engine, this.id);
    this.map.requestRender();
  }

  /** Each feature's color sent, from `featureColor` and `time` at the map's time: every tile asks for its colors */
  private sendFeatureColors(engine: Engine, id: number): void {
    const { featureColor, time } = this.getStyle();
    const now = this.map.clock.time;
    const remember = (spans: Float64Array) => {
      spans.forEach((d) => {
        if (Number.isFinite(d)) this.#dates.add(d);
      });
    };

    this.#coloredAt = now;
    this.#colored = { engine, featureColor, time };
    engine.setTiles3dFeatureColors(
      id,
      featureColor || time ? featureColors(featureColor, time, () => now, remember) : null,
    );
  }
}

/** @internal The box a 3D Tiles layer loads first and to its finest tiles (`refine`), sent: west, south, east, north,
 * bottom, top; none without */
export const sendFocus = (engine: Engine, id: number, box: FitBox | FitBox['bounds'] | undefined): void => {
  const { bounds, bottom = -1e4, top = 1e4 } = !box || Array.isArray(box) ? { bounds: box } : box;
  const focus = bounds ? [...bounds, Math.min(bottom, top), Math.max(bottom, top)] : [];

  engine.setTiles3dFocus(id, Float64Array.from(focus));
};

/** @internal Whether the tiles of the focus box are all loaded (the engine's count of those left), undefined while not */
export const focusLoaded = (pending: number | undefined): true | undefined => (pending === 0 ? true : undefined);

/** @internal The engine's box of a tileset's root (west, south, east, north, bottom, top) as `fitBounds` takes it */
export const boxOf = (box: Float64Array | undefined): FitBox | undefined => {
  if (!box) return undefined;

  const [west = 0, south = 0, east = 0, north = 0, bottom = 0, top = 0] = box;

  return { bounds: [west, south, east, north], bottom, top };
};

/** @internal The engine's ground boxes of a coverage (west, south, east, north each) as an array */
export const boxesOf = (boxes: Float64Array | undefined): number[] | undefined => boxes && [...boxes];

/** @internal A feature of a 3D Tiles tile as the engine gives it (its properties, its index in its tile) */
export const featureOf = (
  hit: [properties: Record<string, unknown> | undefined, feature: number] | undefined,
): Feature<Record<string, unknown>> | undefined => {
  if (!hit) return undefined;

  const [properties, feature] = hit;

  return { type: 'Feature', id: feature, properties: properties ?? {}, geometry: null };
};
