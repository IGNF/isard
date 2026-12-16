/**
 * The glyph files of MapLibre's format (a protobuf per range of 256 code points of a font: each glyph's signed distance
 * field bitmap and metrics, 24 px an em), read: by the page to draw the labels (`glyphs.ts`), by the basemap workers to
 * measure the texts they place along lines.
 */

/** A glyph's box and advance, in pixels at 24 an em */
export interface GlyphMetrics {
  width: number;
  height: number;
  left: number;
  top: number;
  advance: number;
}

/** A protobuf reader, enough for the glyph files */
class Reader {
  pos = 0;
  constructor(private readonly buf: Uint8Array) {}
  get done(): boolean {
    return this.pos >= this.buf.length;
  }
  varint(): number {
    let value = 0;
    let shift = 0;

    for (;;) {
      const b = this.buf[this.pos++] ?? 0;

      value += (b & 0x7f) * 2 ** shift;
      if (b < 0x80) return value;
      shift += 7;
    }
  }
  sint(): number {
    const v = this.varint();

    return v % 2 === 1 ? -(v + 1) / 2 : v / 2;
  }
  bytes(): Uint8Array {
    const n = this.varint();
    const out = this.buf.subarray(this.pos, this.pos + n);

    this.pos += n;

    return out;
  }
  skip(wire: number): void {
    if (wire === 0) this.varint();
    // The length first: `this.pos += this.varint()` would add it to the position before the length was read
    else if (wire === 2) {
      const length = this.varint();

      this.pos += length;
    } else if (wire === 5) this.pos += 4;
    else if (wire === 1) this.pos += 8;
  }
}

/** Glyphs of a range file: code point → metrics and bitmap */
export const parseGlyphs = (buffer: ArrayBuffer): Map<number, { glyph: GlyphMetrics; bitmap: Uint8Array }> => {
  const out = new Map<number, { glyph: GlyphMetrics; bitmap: Uint8Array }>();
  const root = new Reader(new Uint8Array(buffer));

  while (!root.done) {
    const tag = root.varint();

    if (tag >> 3 !== 1) {
      root.skip(tag & 7);
      continue;
    }

    // A fontstack
    const stack = new Reader(root.bytes());

    while (!stack.done) {
      const t = stack.varint();

      if (t >> 3 !== 3) {
        stack.skip(t & 7);
        continue;
      }

      const g = new Reader(stack.bytes());
      let id = 0;
      let bitmap: Uint8Array = new Uint8Array(0);
      const glyph: GlyphMetrics = { width: 0, height: 0, left: 0, top: 0, advance: 0 };

      while (!g.done) {
        const f = g.varint();

        switch (f >> 3) {
          case 1:
            id = g.varint();
            break;
          case 2:
            bitmap = g.bytes();
            break;
          case 3:
            glyph.width = g.varint();
            break;
          case 4:
            glyph.height = g.varint();
            break;
          case 5:
            glyph.left = g.sint();
            break;
          case 6:
            glyph.top = g.sint();
            break;
          case 7:
            glyph.advance = g.varint();
            break;
          default:
            g.skip(f & 7);
        }
      }
      out.set(id, { glyph, bitmap });
    }
  }

  return out;
};

/** The advances of the glyphs of a range file (24 an em), by code point: what a worker measures a text by */
export const glyphAdvances = (buffer: ArrayBuffer): Map<number, number> =>
  new Map([...parseGlyphs(buffer)].map(([id, { glyph }]) => [id, glyph.advance]));
