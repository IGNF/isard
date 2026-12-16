/** A stand-in for the engine's glyph and icon atlases (`addGlyphs`, `addIcon`): each bitmap placed on one row, after
 * the one before, with a texel of room; `addIcon` gives no place to an icon wider than `width` */
export const fakeAtlases = (width = 4096) => {
  let x = 1;
  const next = (w: number): number => {
    const at = x;

    x += w + 1;

    return at;
  };

  return {
    addGlyphs: (_fonts: string[], glyphs: Uint32Array): Int32Array =>
      Int32Array.from({ length: glyphs.length / 2 }, (_, i) => (i % 2 ? 1 : next(glyphs[i * 2 + 2] ?? 0))),
    addIcon: (w: number): Uint32Array => (w > width ? new Uint32Array() : Uint32Array.of(next(w), 1)),
  };
};
