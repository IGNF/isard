/**
 * A map in a React Native app: the Château de Vincennes marked by a circle (`<IsardMapView>`'s `layers`: plain data,
 * as the WebView takes them); a tap elsewhere moves the camera there (the view's ref).
 */
import { IsardMapView, type IsardMapViewHandle, type MapLayer } from 'isard-react-native';
import { useRef } from 'react';
import { AppRegistry, type RootTag, StyleSheet, View } from 'react-native';

const VINCENNES: [number, number] = [2.4358, 48.8427];

const OPTIONS = { center: VINCENNES, zoom: 15, projection: 'mercator' };

const LAYERS: MapLayer[] = [
  {
    id: 'castle',
    type: 'circles',
    data: {
      type: 'Feature',
      properties: { name: 'Château de Vincennes' },
      geometry: { type: 'Point', coordinates: VINCENNES },
    },
    color: '#e8590c',
    radius: 8,
    strokeColor: '#fff',
    strokeWidth: 2,
  },
];

const App = () => {
  const map = useRef<IsardMapViewHandle>(null);

  return (
    <View style={styles.screen}>
      <IsardMapView
        ref={map}
        style={styles.map}
        options={OPTIONS}
        layers={LAYERS}
        // A tap elsewhere: a short move there
        onClick={({ lonLat }) => {
          if (lonLat) map.current?.easeTo({ center: lonLat }, 500).catch(() => undefined);
        }}
      />
    </View>
  );
};

const styles = StyleSheet.create({
  screen: { flex: 1 },
  map: { flex: 1 },
});

// The app's entry: in a React Native app, `index.js` registers it; on the web, React Native for Web runs it in the
// page's #root (an element, where React Native's types know only a native view's tag)
AppRegistry.registerComponent('Basic', () => App);

const root = document.getElementById('root');

if (root) AppRegistry.runApplication('Basic', { rootTag: root as unknown as RootTag, initialProps: {} });
