/**
 * Measure in a React Native app: lengths, areas and heights in space on what is drawn, the roofs of Bâtiments 3D (3D
 * Tiles) as the IGN relief, around the Tour Montparnasse, through isard's API from the app (the view's `api`). A tap
 * picks the point the scene shows there (`pickSurface`: its position and its height above the relief, whatever the
 * layer); its altitude is the relief's (`elevationAt`) and that height. By mode, the points make a line (each
 * segment's length in space and rise), a polygon (its area on the ground and in space: a sloping roof's own surface,
 * its perimeter) or each one a height (its line down to the ground). What is measured is drawn in space (`addLines`
 * with `altitudeReference: 'ground'`), hidden by the buildings in front of it, and its figures told in a sheet of React
 * Native views. Built on the map's API alone: an application's tool, not a layer of the engine.
 */
import { IsardMapView, type IsardMapViewHandle, type IsardObject, ref } from 'isard-react-native';
import { useRef, useState } from 'react';
import { AppRegistry, Pressable, type RootTag, StyleSheet, Text, View } from 'react-native';
import { figuresText, type MeasuredPoint, type MeasureMode, pathOf } from '../../shared/measure.ts';

/** What the points measure: `'distance'` (a line's lengths), `'area'` (a polygon's) or `'height'` (each point's
 * above the ground) */
const MODE: MeasureMode = 'distance';

const OPTIONS = {
  center: [2.3219, 48.8421],
  zoom: 16,
  pitch: 55,
  bearing: 30,
  basemap: 'none',
  // The ground at its altitude (the IGN's RGE ALTI): the buildings' heights are altitudes
  terrain: { model: 'ign' },
};

const App = () => {
  const map = useRef<IsardMapViewHandle>(null);
  const line = useRef<IsardObject>(undefined);
  // The points picked: where, their height above the relief (to draw them there), their altitude above the sea; the
  // latest in a ref too, for a tap whose answer comes after other changes
  const [points, setPoints] = useState<MeasuredPoint[]>([]);
  const picked = useRef<MeasuredPoint[]>([]);

  /** The points changed: the line drawn again, the figures told again */
  const change = (next: MeasuredPoint[]) => {
    picked.current = next;
    line.current?.setData(pathOf(next, MODE));
    setPoints(next);
  };

  // The city drawn by isard's API once the map is there
  const ready = (view: IsardMapViewHandle) => {
    const tiles = view.api.vectorTiles({ style: ref('OPENFREEMAP_STYLES.liberty') });

    tiles.vectors({ buildings3d: view.module('isard').batiments3d({ color: '#ddd8cc' }) });
    tiles.labels();
    // A line in space, added after the buildings: those in front of it hide it
    line.current = view.api.addLines({
      data: pathOf([], MODE),
      color: '#ffcc33',
      width: 4,
      altitudeReference: 'ground',
    });
  };

  return (
    <View style={styles.screen}>
      <IsardMapView
        ref={map}
        style={styles.map}
        options={OPTIONS}
        onReady={ready}
        // A tap picks what the scene shows under it (a roof, a wall, the relief; nothing over the sky), its altitude
        // the relief's there and its height above it
        onClick={async ({ point }) => {
          const view = map.current;
          const hit = await view?.pickSurface(point);

          if (!view || !hit) return;

          const ground = await view.valueOf(view.api.elevationAt(hit.lonLat));
          const altitude = (typeof ground === 'number' ? ground : 0) + hit.height;

          change([...picked.current, { lonLat: hit.lonLat, height: hit.height, altitude }]);
        }}
      />
      <View style={styles.sheet}>
        <Text style={styles.title}>{figuresText(points, MODE)}</Text>
        <View style={styles.row}>
          <Pressable style={styles.button} onPress={() => change(picked.current.slice(0, -1))}>
            <Text style={styles.label}>Undo</Text>
          </Pressable>
          <Pressable style={styles.button} onPress={() => change([])}>
            <Text style={styles.label}>Clear</Text>
          </Pressable>
        </View>
      </View>
    </View>
  );
};

const styles = StyleSheet.create({
  screen: { flex: 1 },
  map: { flex: 1 },
  sheet: {
    position: 'absolute',
    left: 12,
    right: 12,
    bottom: 12,
    padding: 14,
    borderRadius: 14,
    backgroundColor: 'rgba(255, 255, 255, 0.94)',
  },
  title: { fontSize: 15, fontWeight: '600', color: '#1d2433', fontVariant: ['tabular-nums'] },
  row: { flexDirection: 'row', gap: 6, marginTop: 10 },
  button: { paddingVertical: 6, paddingHorizontal: 12, borderRadius: 8, backgroundColor: '#1d2433' },
  label: { color: '#ffffff', fontSize: 13 },
});

// The app's entry: in a React Native app, `index.js` registers it; on the web, React Native for Web runs it in the
// page's #root (an element, where React Native's types know only a native view's tag)
AppRegistry.registerComponent('Measure', () => App);

const root = document.getElementById('root');

if (root) AppRegistry.runApplication('Measure', { rootTag: root as unknown as RootTag, initialProps: {} });
