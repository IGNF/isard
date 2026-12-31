/**
 * The glyph files of the symbol layers (MapLibre's format: a protobuf per range of 256 code points of a font, signed
 * distance fields of 24 px), fetched when the engine says a layer's texts need them (`labelFeatures`) and given to it
 * as they come: it reads them, shapes the texts and packs the glyphs into the map's glyph atlas
 * (`isard_layers::labels::features`). From OpenFreeMap's fonts by default.
 */

import type { Engine } from '../generated/wasm/isard_webgpu.js';
import { httpError, mayPass, request } from '../util/fetch.ts';
import { errorWithoutSecrets, withoutSecrets } from '../util/secrets.ts';

/** OpenFreeMap's fonts, those of its styles (Noto Sans Regular, Bold, Italic) */
export const GLYPHS_URL = 'https://tiles.openfreemap.org/fonts/{fontstack}/{range}.pbf';

/** The font of labels that name none */
export const DEFAULT_FONT = 'Noto Sans Regular';

/** Code points per glyph file */
const RANGE = 256;

/** The glyph files of a map, fetched for its engine */
export class Glyphs {
  /** The fetches under way, by font and first code point: a range asked by two layers at once is fetched once */
  private readonly fetching = new Map<string, Promise<number | undefined>>();
  /** The failures said in the console: a range asked for again after a pause may fail the same way again and again */
  private readonly said = new Set<string>();

  /** `engine`: the map's engine of the moment */
  constructor(
    private readonly engine: () => Engine,
    private readonly url = GLYPHS_URL,
  ) {}

  /** Fetches the ranges of `fonts` starting at `starts` (one each) and gives them to the engine. How long to wait before
   * labelling again (ms) when some failed for a reason that may pass */
  async load(fonts: readonly string[], starts: Uint32Array): Promise<number | undefined> {
    const pauses = await Promise.all(fonts.map((font, i) => this.range(font, starts[i] ?? 0)));
    const failed = pauses.filter((pause) => pause !== undefined);

    return failed.length > 0 ? Math.max(...failed) : undefined;
  }

  private range(font: string, start: number): Promise<number | undefined> {
    const key = `${font}/${start}`;
    const pending = this.fetching.get(key);

    if (pending) return pending;

    const url = this.url
      .replace('{fontstack}', encodeURIComponent(font))
      .replace('{range}', `${start}-${start + RANGE - 1}`);
    const fetched = this.fetched(url, font, start).finally(() => {
      this.fetching.delete(key);
    });

    this.fetching.set(key, fetched);

    return fetched;
  }

  /** A range's file given to the engine of the moment (after a GPU loss, the stand-in engine drops it and the next asks
   * again), or its failure, said in the console */
  private async fetched(url: string, font: string, start: number): Promise<number | undefined> {
    try {
      const response = await request(url);
      const bytes = response.ok ? new Uint8Array(await response.arrayBuffer()) : undefined;

      if (!response.ok) this.sayOnce(url, httpError(url, response.status));
      // Refused (401, 403) too: the page may renew its credentials
      if (mayPass(response.status) || response.status === 401 || response.status === 403) {
        return this.engine().glyphRangeFailed(font, start);
      }
      try {
        this.engine().addGlyphRange(font, start, bytes);
      } catch (error) {
        console.warn(`isard: glyphs ${withoutSecrets(url)}`, errorWithoutSecrets(error));
      }

      return undefined;
    } catch (error) {
      this.sayOnce(url, error);

      return this.engine().glyphRangeFailed(font, start);
    }
  }

  /** Says a range's failure in the console, once */
  private sayOnce(url: string, error: unknown): void {
    const failure = `${url} ${String(error)}`;

    if (!this.said.has(failure)) console.warn('isard: glyphs', errorWithoutSecrets(error));
    this.said.add(failure);
  }
}
