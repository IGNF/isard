/** A stand-in for the engine's icon atlas (`addIcon`): each icon placed on one row, after the one before, with a texel
 * of room; no place for an icon wider than `width` */
export const fakeAtlases = (width = 4096) => {
  let x = 1;
  const next = (w: number): number => {
    const at = x;

    x += w + 1;

    return at;
  };

  return {
    addIcon: (w: number): Uint32Array => (w > width ? new Uint32Array() : Uint32Array.of(next(w), 1)),
  };
};
