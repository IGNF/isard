/**
 * Glyphs for the symbol layers: signed distance fields in MapLibre's glyph format (ranges of 256 code points per
 * protobuf file, 24 px glyphs with a 3 px buffer), loaded on first use (from OpenFreeMap's fonts by default, a vector
 * basemap's labels from the glyphs of its style), their bitmaps packed by the engine into the map's glyph atlas; and
 * the shaping of a label: its lines (explicit and wrapped), their glyphs placed around the anchor.
 */

import type { Anchor } from '../ui/overlay.ts';
import { httpError, request } from '../util/fetch.ts';
import type { Engine } from '../wasm/isard_webgpu.js';
import { type GlyphMetrics, parseGlyphs } from './glyph-ranges.ts';

/** OpenFreeMap's fonts, those of its styles (Noto Sans Regular, Bold, Italic) */
export const GLYPHS_URL = 'https://tiles.openfreemap.org/fonts/{fontstack}/{range}.pbf';

/** The font of labels that name none */
export const DEFAULT_FONT = 'Noto Sans Regular';

/** Size the glyphs are drawn at in the files, and their buffer */
const EM = 24;
const BUFFER = 3;

export interface Glyph extends GlyphMetrics {
  /**
   * Place of its bitmap ((width + 6) × (height + 6)) in the map's glyph atlas, `y` counting the rows of the pages
   * before its own; undefined for an empty one (a space) or once the atlas is full
   */
  x?: number;
  y?: number;
}

/** The glyphs of a map: loaded by range, their bitmaps given to the engine, which packs them into its glyph atlas
 * (`isard_graphic_engine::renderer::glyph_atlas`) and says where */
export class Glyphs {
  private readonly fonts = new Map<string, Map<number, Glyph>>();
  private readonly ranges = new Map<string, Promise<void>>();
  /** Glyph URLs of fonts other than the map's (those of a vector basemap's style) */
  private readonly sources = new Map<string, string>();
  /** The atlas said once that it is full */
  private full = false;

  /** `engine`: the map's engine of the moment */
  constructor(
    private readonly engine: () => Engine,
    private readonly url = GLYPHS_URL,
  ) {}

  /** Loads these fonts from another glyph URL (a style's `glyphs`); a font keeps the first URL given for it */
  register(url: string, fonts: Iterable<string>): void {
    [...fonts].forEach((font) => {
      if (!this.sources.has(font)) this.sources.set(font, url);
    });
  }

  /** Loads the glyphs of these code points in a font */
  async load(font: string, codes: Iterable<number>): Promise<Map<number, Glyph>> {
    const glyphs = this.fonts.get(font) ?? new Map<number, Glyph>();

    this.fonts.set(font, glyphs);

    const starts = new Set([...codes].filter((code) => !glyphs.has(code)).map((code) => Math.floor(code / 256) * 256));

    await Promise.all([...starts].map((start) => this.range(font, start, glyphs)));

    return glyphs;
  }

  private range(font: string, start: number, glyphs: Map<number, Glyph>): Promise<void> {
    const key = `${font}/${start}`;
    const cached = this.ranges.get(key);

    if (cached) return cached;

    const url = (this.sources.get(font) ?? this.url)
      .replace('{fontstack}', encodeURIComponent(font))
      .replace('{range}', `${start}-${start + 255}`);
    const pending = request(url)
      .then((r) => (r.ok ? r.arrayBuffer() : Promise.reject(httpError(url, r.status))))
      .then((buffer) => {
        if (!this.place(font, parseGlyphs(buffer), glyphs)) this.ranges.delete(key);
      })
      .catch((error: unknown) => {
        // A missing range is not retried this session; its characters stay blank
        console.warn('isard: glyphs', error);
      });

    this.ranges.set(key, pending);

    return pending;
  }

  /**
   * Gives a range's bitmaps to the engine, in one call, and keeps its glyphs with their places; false when the map has
   * no engine at the moment (after a GPU loss): the range is loaded again on its next use
   */
  private place(
    font: string,
    parsed: Map<number, { glyph: GlyphMetrics; bitmap: Uint8Array }>,
    glyphs: Map<number, Glyph>,
  ): boolean {
    const inked = [...parsed].flatMap(([code, { glyph, bitmap }]) =>
      glyph.width > 0 && bitmap.length >= (glyph.width + 2 * BUFFER) * (glyph.height + 2 * BUFFER)
        ? [{ code, glyph, bitmap }]
        : [],
    );
    const sizes = Uint32Array.from(
      inked.flatMap(({ code, glyph }) => [0, code, glyph.width + 2 * BUFFER, glyph.height + 2 * BUFFER]),
    );
    const bitmaps = new Uint8Array(inked.reduce((n, { bitmap }) => n + bitmap.length, 0));

    inked.reduce((at, { bitmap }) => {
      bitmaps.set(bitmap, at);

      return at + bitmap.length;
    }, 0);

    // Undefined from the stand-in engine between a GPU loss and the next
    const places: Int32Array | undefined = this.engine().addGlyphs([font], sizes, bitmaps);

    if (!places) return false;
    inked.forEach(({ glyph }, i) => {
      const [x = -1, y = -1] = places.subarray(i * 2, i * 2 + 2);

      if (x >= 0) Object.assign(glyph, { x, y });
      else if (!this.full) {
        this.full = true;
        console.warn('isard: the glyph atlas is full');
      }
    });
    parsed.forEach(({ glyph }, id) => {
      glyphs.set(id, glyph);
    });

    return true;
  }
}

/** A run of text with its own scale (MapLibre's `format` with `font-scale`) and font */
export interface TextPart {
  text: string;
  scale?: number;
  font?: string;
}

export type { Anchor } from '../ui/overlay.ts';

export interface Shaping {
  /** Glyph quads: x, y, width, height (CSS pixels from the anchor), atlas u0, v0, u1, v1, font scale */
  quads: number[][];
  /** Ink box from the anchor: min x, min y, max x, max y */
  box: [number, number, number, number];
  /** Layout box from the anchor, what an icon fitted to the text frames: the advances of its widest line across, its
   * lines' height (`lineHeight` each) down, centered on the ink */
  layout: [number, number, number, number];
}

/** Code points of a text, for loading */
export const codes = (parts: readonly TextPart[]): Set<number> => {
  return new Set(parts.flatMap((p) => [...p.text].map((ch) => ch.codePointAt(0) ?? 32)));
};

/**
 * Lays out a label: lines split at `\n` and wrapped at `maxWidth` ems, centered, the block placed by `anchor` around
 * the anchor point and moved by `offset` (ems); `size` in CSS pixels. Glyphs not loaded take no room.
 */
export const shape = (
  parts: readonly TextPart[],
  glyphsOf: (font: string) => Map<number, Glyph> | undefined,
  options: {
    font: string;
    size: number;
    maxWidth: number;
    lineHeight: number;
    anchor: Anchor;
    offset: [number, number];
  },
): Shaping => {
  const { size, maxWidth, lineHeight, anchor, offset } = options;
  const k = size / EM;

  // Characters with their glyph and scale, split into lines
  type Char = { glyph: Glyph | undefined; scale: number; space: boolean };

  const lines: Char[][] = [[]];

  for (const part of parts) {
    const glyphs = glyphsOf(part.font ?? options.font);

    for (const ch of part.text) {
      if (ch === '\n') {
        lines.push([]);
        continue;
      }

      const code = ch.codePointAt(0) ?? 32;

      lines.at(-1)?.push({ glyph: glyphs?.get(code), scale: part.scale ?? 1, space: /\s/.test(ch) });
    }
  }

  const advance = (c: Char) => (c.glyph?.advance ?? (c.space ? EM / 4 : 0)) * c.scale;
  // Wrapping at spaces, greedy
  const limit = maxWidth * EM;
  const wrapped: Char[][] = [];

  for (const line of lines) {
    let current: Char[] = [];
    let width = 0;
    let lastSpace = -1;

    for (const c of line) {
      current.push(c);
      width += advance(c);
      if (c.space) lastSpace = current.length - 1;
      if (width > limit && lastSpace > 0) {
        wrapped.push(current.slice(0, lastSpace));
        current = current.slice(lastSpace + 1);
        width = current.reduce((s, x) => s + advance(x), 0);
        lastSpace = -1;
      }
    }
    wrapped.push(current);
  }

  // Glyphs on their lines, each line centered on x = 0, in units of the 24 px font
  const quads: number[][] = [];
  let [x0, y0, x1, y1] = [
    Number.POSITIVE_INFINITY,
    Number.POSITIVE_INFINITY,
    Number.NEGATIVE_INFINITY,
    Number.NEGATIVE_INFINITY,
  ];
  let baseline = 0;
  let widest = 0;
  let height = 0;

  wrapped.forEach((line, i) => {
    const scale = Math.max(1, ...line.map((c) => c.scale));

    if (i > 0) baseline += lineHeight * EM * scale;
    height += lineHeight * EM * scale;

    const width = line.reduce((s, c) => s + advance(c), 0);

    widest = Math.max(widest, width);

    let pen = -width / 2;

    for (const c of line) {
      const g = c.glyph;

      if (g && g.x !== undefined && g.y !== undefined && g.width > 0) {
        const qx = pen + (g.left - BUFFER) * c.scale;
        const qy = baseline - (g.top + BUFFER) * c.scale;
        const qw = (g.width + 2 * BUFFER) * c.scale;
        const qh = (g.height + 2 * BUFFER) * c.scale;

        quads.push([qx, qy, qw, qh, g.x, g.y, g.x + g.width + 2 * BUFFER, g.y + g.height + 2 * BUFFER, c.scale]);
        x0 = Math.min(x0, qx + BUFFER * c.scale);
        y0 = Math.min(y0, qy + BUFFER * c.scale);
        x1 = Math.max(x1, qx + qw - BUFFER * c.scale);
        y1 = Math.max(y1, qy + qh - BUFFER * c.scale);
      }
      pen += advance(c);
    }
  });
  if (!quads.length) return { quads, box: [0, 0, 0, 0], layout: [0, 0, 0, 0] };

  // The block placed around the anchor by its ink box
  // The side of the box at the anchor: its start, its end, or its middle
  const side = (start: boolean, end: boolean, lo: number, hi: number) => {
    if (start) return -lo;
    if (end) return -hi;

    return -(lo + hi) / 2;
  };
  const horizontal = side(anchor.includes('left'), anchor.includes('right'), x0, x1);
  const vertical = side(anchor.startsWith('top'), anchor.startsWith('bottom'), y0, y1);
  const dx = horizontal + offset[0] * EM;
  const dy = vertical + offset[1] * EM;

  for (const q of quads) {
    q[0] = ((q[0] ?? 0) + dx) * k;
    q[1] = ((q[1] ?? 0) + dy) * k;
    q[2] = (q[2] ?? 0) * k;
    q[3] = (q[3] ?? 0) * k;
    q[8] = (q[8] ?? 1) * k;
  }

  const middle = (y0 + y1) / 2 + dy;

  height = Math.max(height, y1 - y0);

  return {
    quads,
    box: [(x0 + dx) * k, (y0 + dy) * k, (x1 + dx) * k, (y1 + dy) * k],
    layout: [(dx - widest / 2) * k, (middle - height / 2) * k, (dx + widest / 2) * k, (middle + height / 2) * k],
  };
};
