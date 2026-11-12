/**
 * Elevations from DTED in a React Native app (#267): the relief of the Mont Blanc read from a DTED level 1 cell,
 * composed over the worldwide Terrain Tiles (the map's `terrain` option, its `sources`).
 */
import { IsardMapView, prop } from 'isard-react-native';
import { StyleSheet, View } from 'react-native';
import { CAMERA, LABEL, SUMMIT, TERRAIN } from '../../shared/dted.ts';
import { mount } from '../shared/mount.ts';

const OPTIONS = { ...CAMERA, basemap: 'ign-ortho', terrain: TERRAIN, projection: 'mercator' };

const App = () => (
  <View style={styles.screen}>
    <IsardMapView
      style={styles.map}
      options={OPTIONS}
      layers={[{ id: 'summit', type: 'symbols', data: SUMMIT, text: prop('name'), ...LABEL }]}
    />
  </View>
);

const styles = StyleSheet.create({
  screen: { flex: 1 },
  map: { flex: 1 },
});

mount('Dted', App);
