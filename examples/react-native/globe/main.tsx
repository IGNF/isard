/**
 * The globe in a React Native app: the IGN orthophotos (Géoplateforme; worldwide imagery at low zoom) on a sphere among
 * the stars, turning slowly until the map is touched (a function of the page run at each frame, through isard's API
 * from the app); a tap flies to the point (van Wijk and Nuij's path, as MapLibre's flyTo), the sphere blending into Web
 * Mercator on the way. The Moon and Mars have their own examples (moon, mars).
 */
import { IsardMapView, type IsardMapViewHandle, js } from 'isard-react-native';
import { useRef } from 'react';
import { AppRegistry, type RootTag, StyleSheet, View } from 'react-native';

const OPTIONS = { center: [2.5, 30], zoom: 1.4, projection: 'globe', basemap: 'ign-ortho' };

const App = () => {
  const map = useRef<IsardMapViewHandle>(null);

  // Once the map is there, turns a few degrees a second, a step of the map's frames: a gesture stops it (it stops the
  // map's animation)
  const ready = ({ api }: IsardMapViewHandle) => {
    api.animate(
      js(`(() => {
        let last;
        return (now) => {
          const { center } = map.getCamera();
          map.setCamera({ center: [center[0] + ((now - (last ?? now)) / 1000) * 4, center[1]] });
          last = now;
          return true;
        };
      })()`),
    );
  };

  return (
    <View style={styles.screen}>
      <IsardMapView
        ref={map}
        style={styles.map}
        options={OPTIONS}
        onReady={ready}
        // A tap: a flight there, down to the city
        onClick={({ lonLat }) => {
          if (lonLat) map.current?.flyTo({ center: lonLat, zoom: 12, pitch: 45 }, 5000).catch(() => undefined);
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
AppRegistry.registerComponent('Globe', () => App);

const root = document.getElementById('root');

if (root) AppRegistry.runApplication('Globe', { rootTag: root as unknown as RootTag, initialProps: {} });
