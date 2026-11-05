/**
 * A raster within an area in a React Native app: the coastal chart at sea, over the orthophotos the land keeps (the
 * layer's `mask`, the communes of the coast its polygons, read by isard in the page: the view's `module`), through
 * isard's API from the app (the view's `api`). A button turns the mask over (`setMask`): the chart on the land.
 */
import { IsardMapView, type IsardMapViewHandle, type IsardObject } from 'isard-react-native';
import { useRef, useState } from 'react';
import { AppRegistry, Pressable, type RootTag, StyleSheet, Text, View } from 'react-native';

const OPTIONS = { center: [-2.03, 48.63], zoom: 13.2, basemap: 'ign-ortho', projection: 'mercator' };

/** The communes of the coast, west, south, east, north: their outlines follow it */
const BOX = [-2.2, 48.55, -1.85, 48.72];

const App = () => {
  // The chart and the land, once the map is there
  const chart = useRef<{ layer: IsardObject; land: IsardObject }>(undefined);
  const [outside, setOutside] = useState(true);
  const ready = (view: IsardMapViewHandle) => {
    const isard = view.module('isard');
    // The land: the communes of the coast (ADMIN EXPRESS), kept in the page
    const land = isard.geoplateformeWfs('ADMINEXPRESS-COG.LATEST:commune', BOX);
    const layer = view.api.addRaster(
      isard.geoplateformeWmts('GEOGRAPHICALGRIDSYSTEMS.COASTALMAPS', {
        matrixSet: 'PM_6_16',
        minZoom: 6,
        mask: { polygons: land, outside: true },
      }),
    );

    chart.current = { layer, land };
  };
  const turn = () => {
    if (!chart.current) return;
    chart.current.layer.setMask({ polygons: chart.current.land, outside: !outside });
    setOutside(!outside);
  };

  return (
    <View style={styles.screen}>
      <IsardMapView style={styles.map} options={OPTIONS} onReady={ready} />
      <View style={styles.sheet}>
        <Text style={styles.title}>The coastal chart at sea, the orthophotos on land</Text>
        <Pressable style={styles.choice} onPress={turn}>
          <Text style={styles.label}>{outside ? 'The chart on the land' : 'The chart at sea'}</Text>
        </Pressable>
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
  title: { fontSize: 15, fontWeight: '600', color: '#1d2433' },
  choice: {
    alignSelf: 'flex-start',
    marginTop: 8,
    paddingVertical: 6,
    paddingHorizontal: 10,
    borderRadius: 8,
    borderWidth: 1,
    borderColor: '#ccd1da',
  },
  label: { color: '#1d2433', fontSize: 13 },
});

// The app's entry: in a React Native app, `index.js` registers it; on the web, React Native for Web runs it in the
// page's #root (an element, where React Native's types know only a native view's tag)
AppRegistry.registerComponent('RasterMask', () => App);

const root = document.getElementById('root');

if (root) AppRegistry.runApplication('RasterMask', { rootTag: root as unknown as RootTag, initialProps: {} });
