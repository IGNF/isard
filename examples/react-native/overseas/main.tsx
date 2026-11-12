/**
 * Overseas in UTM in a React Native app: Guadeloupe drawn flat in the Antilles' grid (`projection: 'EPSG:5490'`, UTM
 * 20 N): PLAN IGN over the IGN's relief, the grid's kilometres, the pointer's coordinates in it, the compass facing its
 * north, through isard's API from the app (the view's `api`, `make`).
 */
import { IsardMapView, type IsardMapViewHandle, ref } from 'isard-react-native';
import { StyleSheet, View } from 'react-native';
import { mount } from '../shared/mount.ts';

const OPTIONS = {
  center: [-61.66, 16.044],
  zoom: 12.6,
  pitch: 55,
  bearing: 20,
  projection: 'EPSG:5490',
  basemap: 'ign-plan',
  terrain: { model: 'ign', exaggeration: 1.5 },
  attributionControl: { customAttribution: ref('isard/geoplateforme:IGN_ATTRIBUTION') },
};

const App = () => {
  // The grid and its controls once the map is there
  const ready = (view: IsardMapViewHandle) => {
    const { api } = view;

    api.addCrsGrid({ crs: 'EPSG:5490' });
    api.addControl(view.make('NavigationControl', { visualizePitch: true, north: 'EPSG:5490' }), 'top-right');
    api.addControl(view.make('CoordinatesControl', { crs: 'EPSG:5490' }), 'bottom-left');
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

mount('Overseas', App);
