/** Point lists cut to a tile's square [0, `extent`]: the vector tiles' rings and lines as the workers draw them, or
 * as they are reprojected from another grid (`regrid.ts`) */

/**
 * A ring cut to the square [0, `extent`] (Sutherland–Hodgman), its points interleaved, unclosed: a polygon lying
 * across the tile's edge keeps its part in the tile, along the edge
 */
export const clipRing = (ring: ArrayLike<number>, extent: number): number[] => {
  let points = Array.from(ring);
  const edges: [axis: 0 | 1, bound: number, inside: (v: number) => boolean][] = [
    [0, 0, (v) => v >= 0],
    [0, extent, (v) => v <= extent],
    [1, 0, (v) => v >= 0],
    [1, extent, (v) => v <= extent],
  ];

  for (const [axis, bound, inside] of edges) {
    const out: number[] = [];
    const n = points.length / 2;

    for (let i = 0; i < n; i += 1) {
      const [ax, ay] = [points[i * 2] ?? 0, points[i * 2 + 1] ?? 0];
      const j = (i + 1) % n;
      const [bx, by] = [points[j * 2] ?? 0, points[j * 2 + 1] ?? 0];
      const [a, b] = axis === 0 ? [ax, bx] : [ay, by];

      if (inside(a)) out.push(ax, ay);
      if (inside(a) !== inside(b)) {
        const t = (bound - a) / (b - a);

        out.push(axis === 0 ? bound : ax + (bx - ax) * t, axis === 0 ? ay + (by - ay) * t : bound);
      }
    }
    points = out;
    if (points.length === 0) break;
  }

  return points;
};

/** A line cut to the square [0, `extent`] (Liang–Barsky per segment): its runs inside, each two points at least */
export const clipLine = (line: ArrayLike<number>, extent: number): number[][] => {
  const runs: number[][] = [];
  let run: number[] = [];
  const end = () => {
    if (run.length >= 4) runs.push(run);
    run = [];
  };

  for (let i = 2; i + 1 < line.length; i += 2) {
    const [ax, ay, bx, by] = [line[i - 2] ?? 0, line[i - 1] ?? 0, line[i] ?? 0, line[i + 1] ?? 0];
    const [dx, dy] = [bx - ax, by - ay];
    let [t0, t1] = [0, 1];

    for (const [p, q] of [
      [-dx, ax],
      [dx, extent - ax],
      [-dy, ay],
      [dy, extent - ay],
    ] as const) {
      if (p === 0) {
        if (q < 0) t1 = -1;
      } else if (p < 0) t0 = Math.max(t0, q / p);
      else t1 = Math.min(t1, q / p);
    }
    if (t0 > t1) {
      end();
      continue;
    }
    if (run.length === 0 || t0 > 0) {
      end();
      run.push(ax + dx * t0, ay + dy * t0);
    }
    run.push(ax + dx * t1, ay + dy * t1);
    if (t1 < 1) end();
  }
  end();

  return runs;
};
