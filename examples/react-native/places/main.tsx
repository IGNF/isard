/**
 * isard in a React Native app: places of Paris as circles over the map (`<IsardMapView>`, the map in a WebView),
 * the place tapped named in a sheet of React Native views, a button per place flying the map to it (the view's ref).
 * Here on the web through React Native for Web: the same component runs its page in an iframe, with the same
 * messages as in the app's WebView.
 */
import { IsardMapView, type IsardMapViewHandle, type MapFeature, type MapLayer } from 'isard-react-native';
import { useRef, useState } from 'react';
import { AppRegistry, Pressable, type RootTag, StyleSheet, Text, View } from 'react-native';

/** A place: its name, what it is, where */
const place = (name: string, kind: string, lonLat: [number, number]) => ({
  type: 'Feature' as const,
  properties: { name, kind },
  geometry: { type: 'Point' as const, coordinates: lonLat },
});

const PLACES = [
  place('Louvre', 'Museum', [2.3376, 48.8606]),
  place('Notre-Dame', 'Cathedral', [2.3499, 48.853]),
  place('Eiffel Tower', 'Tower', [2.2945, 48.8584]),
  place('Sacré-Cœur', 'Basilica', [2.3431, 48.8867]),
  place('Panthéon', 'Mausoleum', [2.3464, 48.8462]),
  place('Arc de Triomphe', 'Monument', [2.295, 48.8738]),
];

/** The map's layers: plain data, as the WebView takes them */
const LAYERS: MapLayer[] = [
  {
    id: 'places',
    type: 'circles',
    data: { type: 'FeatureCollection', features: PLACES },
    color: '#e8590c',
    radius: 9,
    strokeColor: '#ffffff',
    strokeWidth: 2.5,
  },
];

const App = () => {
  const map = useRef<IsardMapViewHandle>(null);
  const [picked, setPicked] = useState<MapFeature>();

  return (
    <View style={styles.screen}>
      <IsardMapView
        ref={map}
        style={styles.map}
        options={{ center: [2.3245, 48.8655], zoom: 12.4, pitch: 50, bearing: -12 }}
        layers={LAYERS}
        onClick={({ feature }) => setPicked(feature)}
      />
      <View style={styles.sheet}>
        <Text style={styles.title}>{picked ? String(picked.properties.name) : 'Tap a place'}</Text>
        <Text style={styles.kind}>{picked ? String(picked.properties.kind) : 'or fly to one:'}</Text>
        <View style={styles.row}>
          {PLACES.map(({ properties, geometry }) => (
            <Pressable
              key={properties.name}
              style={styles.button}
              onPress={() => map.current?.flyTo({ center: geometry.coordinates, zoom: 16.5, pitch: 60 })}
            >
              <Text style={styles.label}>{properties.name}</Text>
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
  title: { fontSize: 17, fontWeight: '600', color: '#1d2433' },
  kind: { marginTop: 2, color: '#5b6475' },
  row: { flexDirection: 'row', flexWrap: 'wrap', gap: 6, marginTop: 10 },
  button: { paddingVertical: 6, paddingHorizontal: 10, borderRadius: 8, backgroundColor: '#1d2433' },
  label: { color: '#ffffff', fontSize: 13 },
});

// The app's entry: in a React Native app, `index.js` registers it; on the web, React Native for Web runs it in the
// page's #root (an element, where React Native's types know only a native view's tag)
AppRegistry.registerComponent('Places', () => App);

const root = document.getElementById('root');

if (root) AppRegistry.runApplication('Places', { rootTag: root as unknown as RootTag, initialProps: {} });
