/**
 * A WFS followed in a React Native app: the BD TOPO's buildings of Paris (Géoplateforme WFS) asked for tile by tile
 * around the view as it moves (`followWfs` through the view's `api`), raised to their height; never the whole city at
 * once.
 */
import { IsardMapView, type IsardMapViewHandle, js } from 'isard-react-native';
import { StyleSheet, View } from 'react-native';
import { mount } from '../shared/mount.ts';

const OPTIONS = {
  center: [2.3376, 48.8606],
  zoom: 15.6,
  pitch: 55,
  bearing: -20,
  basemap: 'ign-plan-grey-vector',
  projection: 'mercator',
};

/** The buildings' layer, followed by the map's WFS of the BD TOPO */
const ready = (view: IsardMapViewHandle) => {
  const buildings = view.api.addExtrusions({ data: [], height: js('(p) => p.hauteur ?? 6'), color: '#d9d6cc' });

  view.api.followWfs(buildings, { typeName: 'BDTOPO_V3:batiment', zoom: 16 });
};

const App = () => (
  <View style={styles.screen}>
    <IsardMapView style={styles.map} options={OPTIONS} onReady={ready} />
  </View>
);

const styles = StyleSheet.create({
  screen: { flex: 1 },
  map: { flex: 1 },
});

mount('WfsTiles', App);
