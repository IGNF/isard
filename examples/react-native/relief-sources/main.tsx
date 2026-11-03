/**
 * A relief of several sources in a React Native app: the IGN's terrain model (RGE ALTI, France only) composed over the
 * worldwide Terrain Tiles beyond the border at the Mont Blanc, then a pit dug within a polygon: the view's `options`
 * with `terrain: { sources }` (plain data, as the WebView takes them), chosen in the sheet, a Sentinel-2 image over it;
 * the pit seen close up (`flyTo`).
 */
import { IsardMapView, type IsardMapViewHandle, type MapLayer } from 'isard-react-native';
import { useRef, useState } from 'react';
import { AppRegistry, Pressable, type RootTag, StyleSheet, Text, View } from 'react-native';
import { ATTRIBUTION, CAMERA, RELIEFS, SENTINEL } from '../../shared/relief-sources.ts';

/** The map's options, then with each relief */
const BASE = { ...CAMERA, basemap: 'osm-positron', terrain: true, projection: 'mercator' };
const OPTIONS = RELIEFS.map(({ terrain }) => ({ ...BASE, terrain }));

const LAYERS: MapLayer[] = [{ id: 'sentinel', type: 'raster', url: SENTINEL, attribution: ATTRIBUTION }];

const App = () => {
  const [shown, setShown] = useState(1);
  const map = useRef<IsardMapViewHandle>(null);
  /** A relief, and its view */
  const show = (i: number) => {
    setShown(i);

    const camera = RELIEFS[i]?.camera;

    if (camera) map.current?.flyTo(camera, 2500).catch(() => undefined);
  };

  return (
    <View style={styles.screen}>
      <IsardMapView ref={map} style={styles.map} options={OPTIONS[shown] ?? BASE} layers={LAYERS} />
      <View style={styles.sheet}>
        <Text style={styles.title}>A relief of several sources: the Mont Blanc</Text>
        <View style={styles.choices}>
          {RELIEFS.map(({ name }, i) => (
            <Pressable key={name} style={[styles.choice, i === shown && styles.on]} onPress={() => show(i)}>
              <Text style={[styles.label, i === shown && styles.onLabel]}>{name}</Text>
            </Pressable>
          ))}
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
  title: { fontSize: 15, fontWeight: '600', color: '#1d2433' },
  choices: { flexDirection: 'row', flexWrap: 'wrap', gap: 6, marginTop: 8 },
  choice: { paddingVertical: 6, paddingHorizontal: 10, borderRadius: 8, borderWidth: 1, borderColor: '#ccd1da' },
  label: { color: '#1d2433', fontSize: 13 },
  on: { backgroundColor: '#1d2433', borderColor: '#1d2433' },
  onLabel: { color: '#ffffff' },
});

// The app's entry: in a React Native app, `index.js` registers it; on the web, React Native for Web runs it in the
// page's #root (an element, where React Native's types know only a native view's tag)
AppRegistry.registerComponent('ReliefSources', () => App);

const root = document.getElementById('root');

if (root) AppRegistry.runApplication('ReliefSources', { rootTag: root as unknown as RootTag, initialProps: {} });
