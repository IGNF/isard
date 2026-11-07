/**
 * A radar's coverage in a React Native app: from the Croix de Chamrousse (2253 m), where an aircraft flying at an
 * altitude over the valley of Grenoble is seen (green) and where the relief hides it (red), within 40 km
 * (`setViewshed` with `altitude`, through isard's API from the app), on the IGN relief; the altitude chosen in React
 * Native views, an aircraft flying up the valley and back at it (a models layer on a path, `layers`).
 */
import { IsardMapView, type IsardMapViewHandle, prop } from 'isard-react-native';
import { useRef, useState } from 'react';
import { AppRegistry, Pressable, type RootTag, StyleSheet, Text, View } from 'react-native';
import {
  AIRCRAFT,
  ALTITUDES,
  CAMERA,
  flight,
  LABEL,
  MARK,
  PLAY,
  PROPELLER,
  radar,
  SITE,
} from '../../shared/coverage.ts';

const OPTIONS = { ...CAMERA, basemap: 'ign-ortho', terrain: { model: 'ign' }, projection: 'mercator', time: 0 };

const App = () => {
  const map = useRef<IsardMapViewHandle>(null);
  const [altitude, setAltitude] = useState(ALTITUDES[1] ?? 2500);

  /** The coverage at `chosen`, its button pressed */
  const cover = (chosen: number) => {
    setAltitude(chosen);
    map.current?.api.setViewshed(radar(chosen));
  };

  return (
    <View style={styles.screen}>
      <IsardMapView
        ref={map}
        style={styles.map}
        options={OPTIONS}
        // The radar, marked and named on its summit; the aircraft flying up the valley and back at the altitude shown,
        // above the sea
        layers={[
          { id: 'radar', type: 'circles', data: SITE, ...MARK },
          { id: 'name', type: 'symbols', data: SITE, text: prop('name'), ...LABEL },
          {
            id: 'aircraft',
            type: 'models',
            url: AIRCRAFT,
            instances: flight(altitude),
            altitudeReference: 'sea',
            animation: PROPELLER,
          },
        ]}
        onReady={(view) => {
          view.api.setViewshed(radar(altitude));
          view.api.play(PLAY);
        }}
      />
      <View style={styles.sheet}>
        {ALTITUDES.map((a) => (
          <Pressable key={a} style={[styles.button, a === altitude && styles.on]} onPress={() => cover(a)}>
            <Text style={a === altitude && styles.onText}>{a} m</Text>
          </Pressable>
        ))}
      </View>
    </View>
  );
};

const styles = StyleSheet.create({
  screen: { flex: 1 },
  map: { flex: 1 },
  sheet: { flexDirection: 'row', gap: 6, padding: 8, backgroundColor: '#fff' },
  button: { paddingHorizontal: 10, paddingVertical: 4, borderRadius: 6, borderWidth: 1, borderColor: '#ccc' },
  on: { backgroundColor: '#1f2933', borderColor: '#1f2933' },
  onText: { color: '#fff' },
});

// The app's entry: in a React Native app, `index.js` registers it; on the web, React Native for Web runs it in the
// page's #root (an element, where React Native's types know only a native view's tag)
AppRegistry.registerComponent('Coverage', () => App);

const root = document.getElementById('root');

if (root) AppRegistry.runApplication('Coverage', { rootTag: root as unknown as RootTag, initialProps: {} });
