/**
 * What was corrected in recorded fixtures since the TypeScript they were recorded from: the values that code got wrong,
 * calculated again with PROJ (`cct`, on the PATH) and never with isard's own code.
 */

type LonLat = [lon: number, lat: number];

/** Pairs of numbers through a PROJ operation (its parameters, `-I` first for its inverse), to 12 decimals */
const cct = (operation: readonly string[], pairs: readonly LonLat[]): LonLat[] => {
  const run = Bun.spawnSync(['cct', '-d', '12', ...operation], {
    stdin: new TextEncoder().encode(`${pairs.map(([x, y]) => `${x} ${y} 0 0`).join('\n')}\n`),
  });

  if (!run.success) throw new Error(`cct: ${run.stderr.toString()}`);

  const out = run.stdout.toString().trim().split('\n');

  if (out.length !== pairs.length) throw new Error(`cct: ${out.length} answers for ${pairs.length} points`);

  return out.map((line) => {
    const [x = Number.NaN, y = Number.NaN] = line.trim().split(/\s+/).map(Number);

    return [x, y];
  });
};

/** A line of the MGRS grid is drawn by this many steps, equal in its zone's projection, across the zone's box */
const STEPS = 24;

/** The lines of an MGRS grid, those that stopped at their last step before their zone's edge taken to it: to where the
 * straight stretch to their next step, out of the zone, crosses the edge's meridian */
export const toZoneEdges = (lines: readonly LonLat[][]): LonLat[][] =>
  lines.map((line) => {
    const [first = [0, 0]] = line;
    // A zone's or a band's own edge, along a meridian or a parallel
    const edgeItself = line.every(([lon]) => lon === first[0]) || line.every(([, lat]) => lat === first[1]);

    // Every step in the zone
    if (edgeItself || line.length > STEPS || line.length < 2) return line;

    const middle = line[line.length >> 1] ?? [0, 0];
    const zone = Math.floor((middle[0] + 180) / 6) + 1;
    const west = 6 * zone - 186;
    const utm = ['+proj=utm', `+zone=${zone}`, '+ellps=WGS84', ...(middle[1] < 0 ? ['+south'] : [])];
    const steps = cct(utm, line);
    /** The crossing past the step `inside`, whose neighbour in the zone is `before`; none when the next step is in it */
    const crossing = (inside: number, before: number): LonLat[] => {
      const [x, y] = steps.at(inside) ?? [0, 0];
      const [fromX, fromY] = steps.at(before) ?? [0, 0];
      const [lon, lat] = line.at(inside) ?? [0, 0];
      const [[nextLon, nextLat] = [0, 0]] = cct(['-I', ...utm], [[2 * x - fromX, 2 * y - fromY]]);

      if (nextLon >= west && nextLon <= west + 6) return [];

      const edge = nextLon < west ? west : west + 6;

      return [[edge, lat + ((nextLat - lat) * (edge - lon)) / (nextLon - lon)]];
    };

    return [...crossing(0, 1), ...line, ...crossing(-1, -2)];
  });

/** The point halfway along a line, measured on the ground as its symbols are: on the plane (PROJ's equidistant
 * cylindrical) true to scale at its first point's latitude */
export const middleOf = (points: readonly LonLat[]): LonLat => {
  const [lon, lat] = points[0] ?? [0, 0];
  const plane = ['+proj=eqc', `+lat_ts=${lat}`, `+lon_0=${lon}`, '+R=6378137'];
  const metres = cct(plane, points);
  const lengths = metres.slice(1).map(([x, y], i) => Math.hypot(x - (metres[i]?.[0] ?? 0), y - (metres[i]?.[1] ?? 0)));
  let left = lengths.reduce((sum, length) => sum + length, 0) / 2;
  const stretch = lengths.findIndex((length) => {
    if (left <= length) return true;
    left -= length;

    return false;
  });
  const [x, y] = metres[stretch] ?? [0, 0];
  const [toX, toY] = metres[stretch + 1] ?? [0, 0];
  const share = left / (lengths[stretch] ?? 1);
  const [middle = [0, 0]] = cct(['-I', ...plane], [[x + (toX - x) * share, y + (toY - y) * share]]);

  return middle;
};
