/**
 * Travel times on hover in a React Native app: the streets of the IGN's BD TOPO (Géoplateforme WFS, read by isard and
 * given back to the app) as a network layer, over PLAN.IGN, the walking time from the pointer to every node worked out
 * in the app (Dijkstra), handed to the map in one call, through isard's API from the app (the view's `api`, `module`).
 */
import { IsardMapView, type IsardMapViewHandle } from 'isard-react-native';
import { useEffect, useRef } from 'react';
import { AppRegistry, type RootTag, StyleSheet, View } from 'react-native';

type Point = [lon: number, lat: number];

const BOX = [2.405, 48.835, 2.445, 48.857];
/** Walking speed, metres per second */
const WALK = 1.25;

const OPTIONS = { center: [2.425, 48.846], zoom: 15, basemap: 'ign-plan-grey-vector', projection: 'mercator' };

/** The distance between two points, metres (flat: a few kilometres) */
const metres = (a: Point, b: Point) =>
  Math.hypot((b[0] - a[0]) * Math.cos((a[1] * Math.PI) / 180), b[1] - a[1]) * 111_320;

const isPosition = (value: unknown): value is number[] =>
  Array.isArray(value) && value.length >= 2 && value.every((v) => typeof v === 'number');

const isLonLat = (value: unknown): value is Point => isPosition(value) && value.length === 2;

/** The lines of the streets in GeoJSON features (LineStrings), longitudes and latitudes only */
const linesOf = (value: unknown): Point[][] => {
  if (typeof value !== 'object' || value === null || !('features' in value) || !Array.isArray(value.features))
    return [];

  return value.features.flatMap((feature: unknown) => {
    const geometry = typeof feature === 'object' && feature !== null && 'geometry' in feature ? feature.geometry : null;

    if (typeof geometry !== 'object' || geometry === null || !('type' in geometry) || geometry.type !== 'LineString')
      return [];
    if (!('coordinates' in geometry) || !Array.isArray(geometry.coordinates)) return [];

    const line = geometry.coordinates.filter(isPosition).map(([lon = 0, lat = 0]): Point => [lon, lat]);

    return line.length > 1 ? [line] : [];
  });
};

/** The graph: a node per distinct end of a street, an edge per street, along its line; seconds to walk each */
const graphOf = (lines: Point[][]) => {
  const index = new Map<string, number>();
  const positions: Point[] = [];
  /** The node at a street's end, made if new */
  const node = (point: Point) => {
    const key = `${point[0].toFixed(7)},${point[1].toFixed(7)}`;
    const known = index.get(key);

    if (known !== undefined) return known;
    index.set(key, positions.length);
    positions.push(point);

    return positions.length - 1;
  };
  const ends = lines.map((line): [number, number] => [node(line[0] ?? [0, 0]), node(line.at(-1) ?? [0, 0])]);
  const seconds = lines.map((line) => line.slice(1).reduce((sum, p, i) => sum + metres(line[i] ?? p, p), 0) / WALK);
  // Adjacency, for the runs: the other end of each edge and its seconds
  const around: [other: number, cost: number][][] = positions.map(() => []);

  ends.forEach(([a, b], e) => {
    around[a]?.push([b, seconds[e] ?? 0]);
    around[b]?.push([a, seconds[e] ?? 0]);
  });

  return { positions, ends, seconds, around };
};

type Graph = ReturnType<typeof graphOf>;

/** Seconds from a node (reached in `start` seconds) to every node, -1 where none goes (a plain Dijkstra over a binary
 * heap) */
const times = ({ positions, around }: Graph, source: number, start: number): number[] => {
  const best = positions.map(() => Number.POSITIVE_INFINITY);
  const heap: [time: number, node: number][] = [[start, source]];
  const less = (i: number, j: number) => (heap[i]?.[0] ?? Infinity) < (heap[j]?.[0] ?? Infinity);
  const swap = (i: number, j: number) => {
    const [a, b] = [heap[i], heap[j]];

    if (a && b) [heap[i], heap[j]] = [b, a];
  };

  best[source] = start;
  while (heap.length) {
    const top = heap[0];
    const last = heap.pop();

    if (!top || !last) break;
    // The last one at the top, sifted down
    if (heap.length) {
      heap[0] = last;
      for (let i = 0; ; ) {
        const [l, r] = [2 * i + 1, 2 * i + 2];
        let m = i;

        if (less(l, m)) m = l;
        if (less(r, m)) m = r;
        if (m === i) break;
        swap(i, m);
        i = m;
      }
    }

    const [time, n] = top;

    if (time > (best[n] ?? 0)) continue;
    for (const [other, cost] of around[n] ?? []) {
      if (time + cost < (best[other] ?? 0)) {
        best[other] = time + cost;
        heap.push([time + cost, other]);
        // Sifted up
        for (let i = heap.length - 1; i > 0 && less(i, (i - 1) >> 1); i = (i - 1) >> 1) swap(i, (i - 1) >> 1);
      }
    }
  }

  return best.map((t) => (t < Number.POSITIVE_INFINITY ? t : -1));
};

/** Where a hover is, if over the map */
const lonLatOf = (hover: unknown): Point | undefined =>
  typeof hover === 'object' && hover !== null && 'lonLat' in hover && isLonLat(hover.lonLat) ? hover.lonLat : undefined;

const App = () => {
  const map = useRef<IsardMapViewHandle>(null);

  // The streets read once, the network drawn and its times sent as the pointer moves
  useEffect(() => {
    const view = map.current;

    if (!view) return;

    const roads = view.module('isard/geoplateforme').geoplateformeWfs('BDTOPO_V3:troncon_de_route', BOX);

    view
      .valueOf(roads)
      .then((value) => {
        const lines = linesOf(value);
        const graph = graphOf(lines);
        const { positions, ends, seconds } = graph;
        const network = view.api.addNetwork({
          nodes: positions.flat(),
          edges: ends.flat(),
          lines: {
            start: lines.reduce(
              (starts, line) => {
                starts.push((starts.at(-1) ?? 0) + line.length);

                return starts;
              },
              [0],
            ),
            points: lines.flat(2),
          },
          // Seconds to walk each edge, either way
          costs: seconds.flatMap((s) => [s, s]),
          max: 1200,
          contour: 120,
          width: [
            [13, 1.5],
            [17, 5],
          ],
          halo: 30,
        });
        const shown = { source: -1 };
        /** The times from the node nearest to a point, sent when it is another node */
        const walk = (lonLat: Point) => {
          const [distance, source] = positions.reduce<[number, number]>(
            (nearest, p, i) => {
              const d = metres(lonLat, p);

              return d < nearest[0] ? [d, i] : nearest;
            },
            [Number.POSITIVE_INFINITY, -1],
          );

          if (source < 0 || source === shown.source) return;
          shown.source = source;
          network.setValues(times(graph, source, distance / WALK));
        };

        view.api.on('hover', (hover: unknown) => {
          const lonLat = lonLatOf(hover);

          if (lonLat) walk(lonLat);
        });
        walk([2.425, 48.846]);
      })
      .catch(() => undefined);
  }, []);

  return (
    <View style={styles.screen}>
      <IsardMapView ref={map} style={styles.map} options={OPTIONS} />
    </View>
  );
};

const styles = StyleSheet.create({
  screen: { flex: 1 },
  map: { flex: 1 },
});

// The app's entry: in a React Native app, `index.js` registers it; on the web, React Native for Web runs it in the
// page's #root (an element, where React Native's types know only a native view's tag)
AppRegistry.registerComponent('Network', () => App);

const root = document.getElementById('root');

if (root) AppRegistry.runApplication('Network', { rootTag: root as unknown as RootTag, initialProps: {} });
