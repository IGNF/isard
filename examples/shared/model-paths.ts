/** Trucks driving loops of a few blocks in the streets of the 8th arrondissement and people walking round the Arc de
 * Triomphe:
 * paths of models at the map's time, their animations played with it (the trucks' wheels, the walkers' steps). The
 * streets are OpenStreetMap's (ODbL), their one-way streets kept: a graph of the stretches between junctions, each
 * truck's loop a few stretches at random from a junction and the shortest drive back to it */
import type { LonLat, ModelAnimation, ModelInstance } from 'isard';
import STREETS from './paris-8-streets.json';

/** The Arc de Triomphe */
const CENTER: [number, number] = [2.29504, 48.87378];
/** 30 km/h */
const SPEED = 30 / 3.6;
/** The clock's loop (ms): a few laps of each truck (each a little faster or slower, so that a whole number of laps
 * fills it), one of the walkers */
export const LOOP = 180_000;
/** A walker's pace (m/s), and the circle round the arch it makes in a loop (metres from the arch) */
const PACE = 1.4;
const WALK = (PACE * LOOP) / 1000 / (2 * Math.PI);
/** Points of a lap */
const STEPS = 90;
/** Trucks in the arrondissement's streets, walkers round the arch */
const TRUCKS = 1000;
const WALKERS = 10;

/** The arch seen from above the avenue Kléber, tilted */
export const CAMERA = { center: CENTER, zoom: 16.8, pitch: 55, bearing: -30 };

const SAMPLES = 'https://raw.githubusercontent.com/KhronosGroup/glTF-Sample-Assets/main/Models';
export const TRUCK = `${SAMPLES}/CesiumMilkTruck/glTF-Binary/CesiumMilkTruck.glb`;
export const WALKER = `${SAMPLES}/CesiumMan/glTF-Binary/CesiumMan.glb`;

/** The city's trees' crowns, a summer green */
export const CROWN: [number, number, number, number] = [0.2, 0.42, 0.12, 1];

/** The clips played at the map's time: the wheels turning as fast as the trucks go (a turn in the clip's 1.25 s, 0.64 m
 * wheels at 30 km/h: 2.6 times as fast), the walkers' steps at their pace */
export const WHEELS: ModelAnimation = { clock: true, speed: 2.6 };
export const STRIDE: ModelAnimation = { clock: true, speed: 1 };

/** The point at `radius` metres from the arch, at angle `a` (radians from the east, anticlockwise) */
const around = (radius: number, a: number): [number, number] => [
  CENTER[0] + (radius * Math.cos(a)) / (111_320 * Math.cos((CENTER[1] * Math.PI) / 180)),
  CENTER[1] + (radius * Math.sin(a)) / 110_540,
];

/** `laps` laps of a circle over the clock's loop, from `start` (a fraction of a lap), anticlockwise or not */
const circle = (radius: number, laps: number, start: number, anticlockwise = true) => ({
  points: Array.from({ length: laps * STEPS + 1 }, (_, i) =>
    around(radius, (start + ((anticlockwise ? 1 : -1) * i) / STEPS) * 2 * Math.PI),
  ),
  times: Array.from({ length: laps * STEPS + 1 }, (_, i) => (i / (laps * STEPS)) * LOOP),
});

/** Each walker from its own place round the arch, the other way */
export const WALKING: ModelInstance[] = Array.from({ length: WALKERS }, (_, k) => ({
  path: circle(WALK, 1, k / WALKERS, false),
}));

/** A street: its points, whether it is driven along them only */
interface Street {
  points: LonLat[];
  oneway: boolean;
}

/** A stretch of street from a junction to the next, its points from the one to the other */
interface Edge {
  to: string;
  points: LonLat[];
  metres: number;
}

/** Metres a degree of latitude, and of longitude at the Étoile */
const NORTH = 110_540;
const EAST = 111_320 * Math.cos((48.874 * Math.PI) / 180);

const key = ([lon, lat]: LonLat) => `${lon},${lat}`;

const isLonLat = (c: readonly number[]): c is LonLat => c.length === 2;

const length = (points: readonly LonLat[]) =>
  points.slice(1).reduce((sum, [lon, lat], i) => {
    const [x, y] = points[i] ?? [lon, lat];

    return sum + Math.hypot((lon - x) * EAST, (lat - y) * NORTH);
  }, 0);

/** The streets' graph: from each junction, the stretches driven out of it */
const graphOf = (lines: readonly Street[]): Map<string, Edge[]> => {
  // A junction: a point of several streets, or a street's end
  const seen = new Map<string, number>();

  lines.forEach(({ points }) => {
    points.forEach((p, i) => {
      seen.set(key(p), (seen.get(key(p)) ?? 0) + (i === 0 || i === points.length - 1 ? 2 : 1));
    });
  });

  const graph = new Map<string, Edge[]>();
  const add = (points: LonLat[]) => {
    const from = points[0];
    const to = points.at(-1);

    if (!from || !to || key(from) === key(to)) return;
    graph.set(key(from), [...(graph.get(key(from)) ?? []), { to: key(to), points, metres: length(points) }]);
    if (!graph.has(key(to))) graph.set(key(to), []);
  };

  lines.forEach(({ points, oneway }) => {
    // Cut at each junction
    const cuts = points.flatMap((p, i) =>
      i === 0 || i === points.length - 1 || (seen.get(key(p)) ?? 0) > 1 ? [i] : [],
    );

    cuts.slice(1).forEach((end, k) => {
      const stretch = points.slice(cuts[k], end + 1);

      add(stretch);
      if (!oneway) add([...stretch].reverse());
    });
  });

  return graph;
};

/** The junctions reachable from `start`, along the stretches or against them */
const reach = (graph: Map<string, Edge[]>, start: string, backwards: boolean): Set<string> => {
  const into = new Map<string, string[]>();

  if (backwards) {
    graph.forEach((edges, from) => {
      edges.forEach((e) => {
        into.set(e.to, [...(into.get(e.to) ?? []), from]);
      });
    });
  }

  const found = new Set([start]);
  const queue = [start];

  while (queue.length > 0) {
    const at = queue.pop() ?? start;
    const next = backwards ? (into.get(at) ?? []) : (graph.get(at) ?? []).map((e) => e.to);

    next
      .filter((n) => !found.has(n))
      .forEach((n) => {
        found.add(n);
        queue.push(n);
      });
  }

  return found;
};

/** A seeded random number in [0, 1) (mulberry32): the same loops at each load */
const random = (seed: number) => {
  let state = seed;

  return () => {
    state = (state + 0x6d2b79f5) | 0;

    let t = Math.imul(state ^ (state >>> 15), 1 | state);

    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;

    return ((t ^ (t >>> 14)) >>> 0) / 4_294_967_296;
  };
};

/** A junction to be reached: its distance, the order it was found in (to break ties as the Python example does) */
type Open = [metres: number, order: number, at: string];

const before = (a: Open, b: Open) => a[0] < b[0] || (a[0] === b[0] && a[1] < b[1]);

/** `item` into the binary heap `heap`, the nearest first */
const push = (heap: Open[], item: Open) => {
  let i = heap.push(item) - 1;

  while (i > 0) {
    const parent = (i - 1) >> 1;
    const [a, b] = [heap[i], heap[parent]];

    if (!a || !b || !before(a, b)) break;
    [heap[i], heap[parent]] = [b, a];
    i = parent;
  }
};

/** The nearest out of the binary heap `heap` */
const pop = (heap: Open[]): Open | undefined => {
  const top = heap[0];
  const last = heap.pop();

  if (heap.length === 0 || !last) return top;
  heap[0] = last;

  for (let i = 0; ; ) {
    const [l, r] = [2 * i + 1, 2 * i + 2];
    const left = heap[l];
    const right = heap[r];
    const child = right && left && before(right, left) ? r : l;
    const [a, b] = [heap[child], heap[i]];

    if (!a || !b || !before(a, b)) break;
    [heap[child], heap[i]] = [b, a];
    i = child;
  }

  return top;
};

/** The shortest drive from `from` to `to` (Dijkstra), its stretches */
const shortest = (graph: Map<string, Edge[]>, from: string, to: string): Edge[] => {
  const distance = new Map([[from, 0]]);
  const via = new Map<string, [string, Edge]>();
  const open: Open[] = [[0, 0, from]];
  let order = 0;

  for (let item = pop(open); item; item = pop(open)) {
    const [metres, , at] = item;

    if (at === to) break;
    if (metres > (distance.get(at) ?? Infinity)) continue;
    (graph.get(at) ?? []).forEach((e) => {
      const d = metres + e.metres;

      if (d < (distance.get(e.to) ?? Infinity)) {
        distance.set(e.to, d);
        via.set(e.to, [at, e]);
        order += 1;
        push(open, [d, order, e.to]);
      }
    });
  }

  const route: Edge[] = [];

  for (let at = to; at !== from; ) {
    const step = via.get(at);

    if (!step) return [];
    route.unshift(step[1]);
    at = step[0];
  }

  return route;
};

/** A loop from `start`: a few stretches at random (no turning back), then the shortest drive back to it */
const loopFrom = (graph: Map<string, Edge[]>, start: string, next: () => number, stretches: number): Edge[] => {
  const out: Edge[] = [];
  let at = start;
  let from = '';

  for (let k = 0; k < stretches; k += 1) {
    const all = graph.get(at) ?? [];
    const ahead = all.filter((e) => e.to !== from);
    const choices = ahead.length > 0 ? ahead : all;
    const edge = choices[Math.floor(next() * choices.length)];

    if (!edge) break;
    out.push(edge);
    from = at;
    at = edge.to;
  }

  return [...out, ...shortest(graph, at, start)];
};

/** The points of `edges` one after another, each `metres` to the right of the street's middle (the lane driven) */
const lane = (edges: readonly Edge[], metres: number): LonLat[] => {
  const points = edges.flatMap((e, i) => (i === 0 ? e.points : e.points.slice(1)));

  return points.map(([lon, lat], i) => {
    const [ax, ay] = points[Math.max(0, i - 1)] ?? [lon, lat];
    const [bx, by] = points[Math.min(points.length - 1, i + 1)] ?? [lon, lat];
    const [dx, dy] = [(bx - ax) * EAST, (by - ay) * NORTH];
    const d = Math.hypot(dx, dy) || 1;

    // The right of the way driven: (dy, -dx)
    return [lon + ((dy / d) * metres) / EAST, lat + ((-dx / d) * metres) / NORTH];
  });
};

/** `count` vehicles, each driving its own loop of a few blocks again and again over the clock's `loop` (ms), at about
 * `speed` m/s (each a little faster or slower, so that a whole number of laps fills the loop) */
const vehicles = (
  streets: readonly Street[],
  { count, loop, speed, seed = 7 }: { count: number; loop: number; speed: number; seed?: number },
): ModelInstance[] => {
  const all = graphOf(streets);
  const next = random(seed);
  // The junctions every other can be driven to and back from: the streets cut at the area's edge left out
  const middle = [...all.keys()].reduce((best, k) =>
    (all.get(k)?.length ?? 0) > (all.get(best)?.length ?? 0) ? k : best,
  );
  const ahead = reach(all, middle, false);
  const back = reach(all, middle, true);
  const kept = new Map(
    [...all]
      .filter(([k]) => ahead.has(k) && back.has(k))
      .map(([k, edges]): [string, Edge[]] => [k, edges.filter((e) => ahead.has(e.to) && back.has(e.to))]),
  );
  const junctions = [...kept.keys()];

  return Array.from({ length: count }, () => {
    const start = junctions[Math.floor(next() * junctions.length)] ?? middle;
    const points = lane(loopFrom(kept, start, next, 3 + Math.floor(next() * 4)), 2.5);
    const metres = length(points);
    const laps = Math.max(1, Math.round((speed * loop) / 1000 / metres));
    const lap = loop / laps;
    // Metres driven at each point of a lap
    const along = points.map((_, i) => length(points.slice(Math.max(0, i - 1), i + 1)));

    along.forEach((d, i) => {
      along[i] = d + (along[i - 1] ?? 0);
    });
    const path = Array.from({ length: laps }, (_, l) => points.slice(l === 0 ? 0 : 1)).flat();
    const times = Array.from({ length: laps }, (_, l) =>
      along.slice(l === 0 ? 0 : 1).map((d) => l * lap + (d / metres) * lap),
    ).flat();

    return { path: { points: path, times }, heading: 0, scale: 1.5 };
  });
};

/** The trucks, each its own loop from its own junction anywhere in the arrondissement, on the right of the street */
export const INSTANCES: ModelInstance[] = vehicles(
  STREETS.features.map((f) => ({
    points: f.geometry.coordinates.flatMap((c) => (isLonLat(c) ? [c] : [])),
    oneway: f.properties.oneway === 1,
  })),
  {
    count: TRUCKS,
    loop: LOOP,
    speed: SPEED,
  },
);
