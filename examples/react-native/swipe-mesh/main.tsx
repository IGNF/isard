/**
 * Swipe on a textured mesh in a React Native app: the photomeshes of the Eurométropole de Strasbourg (open data, 3D
 * Tiles) of 2018 and of 2022 around the cathedral, alone (no relief nor imagery), either side of a line in the middle
 * of the map, through isard's API from the app (the view's `api`). The 2018 mesh is shown left of the line only, the
 * 2022 one right of it only (`setSwipe`'s `other`): two meshes of the same place, never drawn over each other. The map
 * turns and tilts under the line.
 */
import { IsardMapView, type IsardMapViewHandle, js } from 'isard-react-native';
import { useEffect, useRef } from 'react';
import { AppRegistry, type RootTag, StyleSheet, View } from 'react-native';

const PHOTOMESHES = 'https://s3.eu-west-2.wasabisys.com/ems-sgct-photomaillage/ODACIT';

const OPTIONS = {
  center: [7.7505, 48.5817],
  zoom: 17,
  pitch: 60,
  bearing: 70,
  // The meshes alone: no relief nor imagery under them (at their ground's height, they would show through)
  basemap: 'none',
  // 3D Tiles at once: the engine that draws them from the start, not after the one without them
  tiles3d: true,
};

/** The map's new size, as its `resize` event gives it */
const isSize = (value: unknown): value is { width: number } =>
  typeof value === 'object' && value !== null && 'width' in value && typeof value.width === 'number';

const App = () => {
  const map = useRef<IsardMapViewHandle>(null);

  // The meshes and the swipe set by isard's API, once: the calls wait in order for the map
  useEffect(() => {
    const api = map.current?.api;

    if (!api) return;

    // The layers as objects of the page, to swipe them. The 2018 mesh is ContextCapture's: its geometric errors call
    // for a lower threshold, for the same detail on screen
    const before = api.addTiles3d({ url: `${PHOTOMESHES}/EMS_PM2018_Upgraded/tileset.json`, maxScreenSpaceError: 4 });
    const after = api.addTiles3d({ url: `${PHOTOMESHES}/EMS_PM2022/tileset.json`, maxScreenSpaceError: 16 });

    // The line in the middle, kept there as the map changes size (another place: `position: 300`, CSS pixels from the
    // left)
    api.setSwipe({ position: js('map.getContainer().clientWidth / 2'), layers: [before], other: [after] });
    api.on('resize', (size: unknown) => {
      if (isSize(size)) api.setSwipe({ position: size.width / 2, layers: [before], other: [after] });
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
AppRegistry.registerComponent('SwipeMesh', () => App);

const root = document.getElementById('root');

if (root) AppRegistry.runApplication('SwipeMesh', { rootTag: root as unknown as RootTag, initialProps: {} });
