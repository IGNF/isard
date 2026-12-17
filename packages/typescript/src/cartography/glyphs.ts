/**
 * The glyph files of the symbol layers (MapLibre's format: a protobuf per range of 256 code points of a font, signed
 * distance fields of 24 px), fetched when the engine says a layer's texts need them (`labelFeatures`) and given to it
 * as they come: it reads them, shapes the texts and packs the glyphs into the map's glyph atlas
 * (`isard_layers::labels::features`). From OpenFreeMap's fonts by default.
 */

import { httpError, request } from '../util/fetch.ts';
import type { Engine } from '../wasm/isard_webgpu.js';

/** OpenFreeMap's fonts, those of its styles (Noto Sans Regular, Bold, Italic) */
export const GLYPHS_URL = 'https://tiles.openfreemap.org/fonts/{fontstack}/{range}.pbf';

/** The font of labels that name none */
export const DEFAULT_FONT = 'Noto Sans Regular';

/** Code points per glyph file */
const RANGE = 256;

/** The glyph files of a map, fetched for its engine */
export class Glyphs {
  /** The fetches under way, by font and first code point: a range asked by two layers at once is fetched once */
  private readonly fetching = new Map<string, Promise<void>>();

  /** `engine`: the map's engine of the moment */
  constructor(
    private readonly engine: () => Engine,
    private readonly url = GLYPHS_URL,
  ) {}

  /** Fetches the ranges of `fonts` starting at `starts` (one each) and gives them to the engine */
  async load(fonts: readonly string[], starts: Uint32Array): Promise<void> {
    await Promise.all(fonts.map((font, i) => this.range(font, starts[i] ?? 0)));
  }

  private range(font: string, start: number): Promise<void> {
    const key = `${font}/${start}`;
    const pending = this.fetching.get(key);

    if (pending) return pending;

    const url = this.url
      .replace('{fontstack}', encodeURIComponent(font))
      .replace('{range}', `${start}-${start + RANGE - 1}`);
    const fetched = request(url)
      .then((r) => (r.ok ? r.arrayBuffer() : Promise.reject(httpError(url, r.status))))
      .then(
        (buffer) => new Uint8Array(buffer),
        (error: unknown) => {
          // A missing range is not asked for again by the engine; its characters stay blank
          console.warn('isard: glyphs', error);

          return undefined;
        },
      )
      .then((bytes) => {
        // Given to the engine of the moment: after a GPU loss, the stand-in engine drops it and the next asks again
        this.engine().addGlyphRange(font, start, bytes);
      })
      .finally(() => {
        this.fetching.delete(key);
      });

    this.fetching.set(key, fetched);

    return fetched;
  }
}
