/**
 * The 3D Tiles layer's base, under its class generated from the Rust declaration (`generated/city/tiles3d.ts`): its
 * error scaled by the map's quality, its features' colors; and the converters of its settings and of the engine's
 * answers.
 */

import type { Feature } from '../data/features.ts';
import type { SplatsOptions, Tiles3dOptions } from '../generated/city/tiles3d.ts';
import type { Tiles3dStyle } from '../generated/types.ts';
import type { Engine } from '../generated/wasm/isard_webgpu.js';
import { Layer } from '../layers/layers.ts';
import { rgb } from '../settings.ts';
import type { FeatureColor, FitBox, LayerHost } from '../types.ts';
import { absoluteUrl } from '../util/absolute-url.ts';
import { parseCssColor } from '../util/color.ts';

/** The engine's colors of a tile's features from a `featureColor`: RGBA bytes for each (alpha 0: the layer's color, for
 * a text that is not a color too, said once), the CSS colors parsed once each */
const featureColors = (color: FeatureColor) => {
  const parsed = new Map<string, number[]>();
  let told = false;
  const bytesOf = (css: string) => {
    const known = parsed.get(css);

    if (known) return known;

    const color = parseCssColor(css);
    const made = color ? [...color.slice(0, 3).map((c) => Math.round(c * 255)), 255] : [0, 0, 0, 0];

    if (!color && !told) {
      told = true;
      console.warn(`isard: featureColor: "${css}" is not a CSS color: the layer's color drawn`);
    }

    parsed.set(css, made);

    return made;
  };

  return (properties: Record<string, unknown>[] | undefined, count: number): Uint8Array => {
    const rgba = new Uint8Array(count * 4);

    for (let i = 0; i < count; i += 1) {
      const css = color(properties?.[i] ?? {}, i);

      if (css) rgba.set(bytesOf(css), i * 4);
    }

    return rgba;
  };
};

/** The function the features' colors were last asked of, in which engine */
interface Colored {
  engine: Engine;
  featureColor: FeatureColor | undefined;
}

/** For `map.addSplats`: the layer's URL is a file of splats placed so, not a tileset */
interface PlacedSplats {
  splats?: SplatsOptions;
}

/** @internal `map.addSplats`' options as a 3D Tiles layer's: the file's URL and opacity, its placement */
export const splatsOptions = (options: SplatsOptions): Tiles3dOptions & PlacedSplats => ({
  url: options.url,
  opacity: options.opacity,
  visible: options.visible,
  splats: options,
});

/** The 3D Tiles layer's base: what its generated class sends with what the layer knows besides its settings */
export abstract class Tiles3dLayerBase extends Layer {
  #colored: Colored | undefined;
  #shown = true;

  /** @internal */
  constructor(
    map: LayerHost,
    private readonly options: Tiles3dOptions & PlacedSplats,
  ) {
    super(map);
  }

  abstract getStyle(): Tiles3dStyle;

  /** @internal What the engine's `addTiles3d` takes: its URL absolute against the page (the decoding workers resolve
   * its tiles' URIs against it, elsewhere than the page), its error scaled by the map's quality, and for a file of
   * splats its placement as JSON (the engine makes its tileset of one tile) */
  protected engineValues() {
    const { url, geoid, compressTextures, splats } = this.options;
    const placement = splats && {
      position: splats.position,
      heading: splats.heading,
      scale: splats.scale,
      up: splats.up,
      radius: splats.radius,
    };

    return {
      url: absoluteUrl(url),
      maxError: this.getStyle().maxScreenSpaceError * this.map.quality.errorScale,
      geoid,
      compressTextures,
      splats: placement && JSON.stringify(placement),
    };
  }

  /** @internal Its style sent to layer `id` of `engine`: its error coarser far away at a lower quality; its features
   * colored again only when their function changed, or in a new engine */
  protected sendStyle(engine: Engine, id: number, style: Tiles3dStyle): void {
    const { maxScreenSpaceError, opacity, pointSize, color, featureColor, time } = style;
    const error = maxScreenSpaceError * this.map.quality.errorScale;
    const colored = this.#colored;

    engine.setTiles3dStyle(id, error, opacity, pointSize, new Float32Array(color ? rgb(color, 'color') : []));
    engine.setTiles3dTime(id, time?.start, time?.end);
    if (!this.#shown) engine.setTiles3dShown(id, false);
    if (colored?.engine === engine && colored.featureColor === featureColor) return;
    this.#colored = { engine, featureColor };
    engine.setTiles3dFeatureColors(id, featureColor ? featureColors(featureColor) : null);
  }

  /** @internal Shows the buildings or hides them, with the vector layer they stand on (`VectorsOptions.buildings3d`) */
  setShown(shown: boolean): void {
    this.#shown = shown;
    if (this.id >= 0) this.map.engine.setTiles3dShown(this.id, shown);
  }

  /** @internal */
  override qualityChanged(): void {
    if (this.id >= 0) this.sendStyle(this.map.engine, this.id, this.getStyle());
  }
}

/** The heights of a focus box given without (metres): under and over anything that stands on the Earth */
const ANY_HEIGHT = { bottom: -10_000, top: 10_000 };

/** @internal The box a 3D Tiles layer loads first and to its finest tiles (`refine`), sent: west, south, east, north,
 * bottom, top; none without */
export const sendFocus = (engine: Engine, id: number, box: FitBox | FitBox['bounds'] | undefined): void => {
  const {
    bounds,
    bottom = ANY_HEIGHT.bottom,
    top = ANY_HEIGHT.top,
  } = !box || Array.isArray(box) ? { bounds: box } : box;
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
