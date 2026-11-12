/**
 * A polar view in a React Native app (#252): the map drawn flat in NSIDC's north polar stereographic projection (the
 * map's `projection` option), its grid in kilometres, the pointer's coordinates in it, the compass facing its north
 * (through isard's API from the app: the view's `api`).
 */
import { IsardMapView, type IsardMapViewHandle } from 'isard-react-native';
import { StyleSheet, View } from 'react-native';
import { CAMERA, POLAR } from '../../shared/polar.ts';
import { mount } from '../shared/mount.ts';

const OPTIONS = { ...CAMERA, projection: POLAR };

const App = () => {
  const ready = (view: IsardMapViewHandle) => {
    view.api.addCrsGrid({ crs: POLAR });
    view.api.addControl(view.make('NavigationControl', { north: POLAR }), 'top-right');
    view.api.addControl(view.make('CoordinatesControl', { crs: POLAR, label: 'EPSG:3413' }), 'bottom-left');
  };

  return (
    <View style={styles.screen}>
      <IsardMapView style={styles.map} options={OPTIONS} onReady={ready} />
    </View>
  );
};

const styles = StyleSheet.create({
  screen: { flex: 1 },
  map: { flex: 1 },
});

mount('Polar', App);
