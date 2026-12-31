/** A stand-in for the engine's icon atlas (`addIcon`, `removeIcon`): each icon placed on one row, after the one before,
 * with a texel of room, or where one as wide was removed; no place for an icon wider than `width` */
export const fakeAtlases = (width = 4096) => {
  let x = 1;
  const free: { x: number; width: number }[] = [];
  const next = (w: number): number => {
    const at = x;
    const again = free.findIndex((place) => place.width === w);

    if (again >= 0) return free.splice(again, 1)[0]?.x ?? 0;

    x += w + 1;

    return at;
  };

  return {
    addIcon: (w: number): Uint32Array => (w > width ? new Uint32Array() : Uint32Array.of(next(w), 1)),
    removeIcon: (x: number, _y: number, width: number): boolean => {
      free.push({ x, width });

      return true;
    },
  };
};
