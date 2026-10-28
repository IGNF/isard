/**
 * Swipe in a React Native app: two states of a place on either side of a line. The IGN orthophotos of 1950-1965 over
 * today's (Saint-Denis and the Stade de France, built since), the old ones shown left of the line only (`setSwipe`),
 * the line in the middle of the map, through isard's API from the app (the view's `api`).
 */
import { IsardMapView, type IsardMapViewHandle, js } from 'isard-react-native';
import { useEffect, useRef } from 'react';
import { AppRegistry, type RootTag, StyleSheet, View } from 'react-native';

const OPTIONS = { center: [2.3601, 48.9245], zoom: 15.5, basemap: 'ign-ortho', projection: 'mercator' };

/** The map's new size, as its `resize` event gives it */
const isSize = (value: unknown): value is { width: number } =>
  typeof value === 'object' && value !== null && 'width' in value && typeof value.width === 'number';

const App = () => {
  const map = useRef<IsardMapViewHandle>(null);

  // The layers and the swipe set by isard's API, once: the calls wait in order for the map
  useEffect(() => {
    const view = map.current;

    if (!view) return;

    const { api } = view;
    const old = api.addRaster(
      view.module('isard').geoplateformeWmts('ORTHOIMAGERY.ORTHOPHOTOS.1950-1965', { maxZoom: 18 }),
    );

    // The line in the middle, kept there as the map changes size (another place: `position: 300`, CSS pixels from the
    // left)
    api.setSwipe({ position: js('map.getContainer().clientWidth / 2'), layers: [old] });
    api.on('resize', (size: unknown) => {
      if (isSize(size)) api.setSwipe({ position: size.width / 2, layers: [old] });
    });
  }, []);

  return (
    <View style={styles.screen}>
      <IsardMapView ref={map} style={styles.map} options={OPTIONS} />
    </View>
  );
};

const styles = StyleSheet.create({
  screen: { flex: 1 },
  map: { flex: 1 },
});

// The app's entry: in a React Native app, `index.js` registers it; on the web, React Native for Web runs it in the
// page's #root (an element, where React Native's types know only a native view's tag)
AppRegistry.registerComponent('Swipe', () => App);

const root = document.getElementById('root');

if (root) AppRegistry.runApplication('Swipe', { rootTag: root as unknown as RootTag, initialProps: {} });
