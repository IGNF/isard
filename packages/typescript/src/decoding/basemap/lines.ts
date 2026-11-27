/** Points along a tile's lines and in its rings (tile units, x and y interleaved): what the basemap workers' tasks
 * place labels, lamps, furniture and trees by */

/** Points every `spacing` along a line (tile units, x and y interleaved), the first `first` in (by default half a
 * spacing, the middle of a shorter line): each point, the segment it lies on and how far along the line it is (x, y,
 * x0, y0, x1, y1, the distance) */
export const lineAnchors = (line: ArrayLike<number>, spacing: number, first?: number): number[][] => {
  let length = 0;

  for (let i = 2; i + 1 < line.length; i += 2) {
    length += Math.hypot((line[i] ?? 0) - (line[i - 2] ?? 0), (line[i + 1] ?? 0) - (line[i - 1] ?? 0));
  }

  const out: number[][] = [];

  if (!(length > 0) || !(spacing > 0)) return out;

  let next = first ?? Math.min(spacing / 2, length / 2);
  let walked = 0;

  for (let i = 2; i + 1 < line.length; i += 2) {
    const [ax, ay, bx, by] = [line[i - 2] ?? 0, line[i - 1] ?? 0, line[i] ?? 0, line[i + 1] ?? 0];
    const d = Math.hypot(bx - ax, by - ay);

    while (d > 0 && next <= walked + d) {
      const t = (next - walked) / d;

      out.push([ax + (bx - ax) * t, ay + (by - ay) * t, ax, ay, bx, by, next]);
      next += spacing;
    }
    walked += d;
  }

  return out;
};

/** The point `offset` (tile units) beside a line's anchor (`lineAnchors`), the `k`th anchor's on one side of the line,
 * the next one's on the other: x, y and its heading facing the line (degrees; y towards the south in the tile) */
export const besideLine = (
  anchor: readonly number[],
  k: number,
  offset: number,
): [x: number, y: number, heading: number] => {
  const [px = 0, py = 0, ax = 0, ay = 0, bx = 0, by = 0] = anchor;
  const length = Math.hypot(bx - ax, by - ay) || 1;
  const sign = k % 2 === 0 ? 1 : -1;
  const [nx, ny] = [(-(by - ay) / length) * sign, ((bx - ax) / length) * sign];

  return [px + nx * offset, py + ny * offset, (Math.atan2(-nx, ny) * 180) / Math.PI];
};

/** The part of a line (tile units, interleaved) from `from` to `to` along it (distances from its start) */
export const lineBetween = (line: ArrayLike<number>, from: number, to: number): number[] => {
  const out: number[] = [];
  let walked = 0;

  for (let i = 2; i + 1 < line.length; i += 2) {
    const [ax, ay, bx, by] = [line[i - 2] ?? 0, line[i - 1] ?? 0, line[i] ?? 0, line[i + 1] ?? 0];
    const d = Math.hypot(bx - ax, by - ay);
    const [s0, s1] = [walked, walked + d];

    walked = s1;
    if (d <= 0 || s1 < from || s0 > to) continue;

    const at = (s: number) => [ax + ((bx - ax) * (s - s0)) / d, ay + ((by - ay) * (s - s0)) / d];

    if (out.length === 0) out.push(...at(Math.max(from, s0)));
    out.push(...at(Math.min(to, s1)));
  }

  return out;
};

/** Whether a point lies in rings (interleaved points, unclosed or closed), even-odd: the holes cut out */
export const inRings = (rings: readonly ArrayLike<number>[], px: number, py: number): boolean =>
  rings.reduce((inside, ring) => {
    const n = ring.length / 2;
    let crossings = 0;

    for (let i = 0, j = n - 1; i < n; j = i, i += 1) {
      const [xi, yi, xj, yj] = [ring[i * 2] ?? 0, ring[i * 2 + 1] ?? 0, ring[j * 2] ?? 0, ring[j * 2 + 1] ?? 0];

      if (yi > py !== yj > py && px < ((xj - xi) * (py - yi)) / (yj - yi) + xi) crossings += 1;
    }

    return crossings % 2 === 1 ? !inside : inside;
  }, false);

/** Pushes a line's points but its first onto `target`: the line follows `target`, starting where it ends */
const appendAfterFirst = (target: number[], line: ArrayLike<number>): void => {
  for (let i = 2; i < line.length; i += 1) target.push(line[i] ?? 0);
};

/**
 * A tile's lines of the same text joined where one ends and the next starts, as MapLibre does (`mergeLines`) before
 * placing texts along them: a street cut at every crossing becomes one line, labelled every `symbol-spacing` along it
 * instead of once per piece. Lines join in their own direction only, as in MapLibre; a joined line keeps the `label`
 * of one of its pieces, which all have the same text. Tile units, x and y interleaved
 */
export const mergeLines = <T>(
  pieces: readonly { text: string; line: ArrayLike<number>; label: T }[],
): { line: number[]; label: T }[] => {
  const merged: ({ line: number[]; label: T } | undefined)[] = [];
  // Which joined line starts, or ends, at a point with a given text (keys `text:x:y`)
  const startingAt = new Map<string, number>();
  const endingAt = new Map<string, number>();
  const firstKey = (text: string, line: ArrayLike<number>) => `${text}:${line[0]}:${line[1]}`;
  const lastKey = (text: string, line: ArrayLike<number>) =>
    `${text}:${line[line.length - 2]}:${line[line.length - 1]}`;

  for (const { text, line, label } of pieces) {
    const start = firstKey(text, line);
    const end = lastKey(text, line);
    const before = endingAt.get(start);
    const after = startingAt.get(end);
    const previous = before === undefined ? undefined : merged[before];
    const next = after === undefined ? undefined : merged[after];

    if (before !== undefined && previous && after !== undefined && next && before !== after) {
      // Between two lines: the three become the first one
      appendAfterFirst(previous.line, line);
      appendAfterFirst(previous.line, next.line);
      merged[after] = undefined;
      endingAt.delete(start);
      startingAt.delete(end);
      endingAt.set(lastKey(text, next.line), before);
    } else if (before !== undefined && previous) {
      appendAfterFirst(previous.line, line);
      endingAt.delete(start);
      endingAt.set(end, before);
    } else if (after !== undefined && next) {
      const joined = Array.from(line);

      appendAfterFirst(joined, next.line);
      next.line = joined;
      startingAt.delete(end);
      startingAt.set(start, after);
    } else {
      startingAt.set(start, merged.length);
      endingAt.set(end, merged.length);
      merged.push({ line: Array.from(line), label });
    }
  }

  return merged.filter((m) => m !== undefined);
};
