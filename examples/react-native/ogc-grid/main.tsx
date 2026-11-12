/**
 * Vector tiles in another grid in a React Native app (#252): the Moselle's vineyards from an OGC API - Tiles tileset in
 * UTM zone 32N (`ogcSource(url, { tileMatrixSet })`, read by isard in the page), redrawn as Web Mercator tiles by the
 * map's workers; through isard's API from the app (the view's `api`).
 */
import { IsardMapView, type IsardMapViewHandle } from 'isard-react-native';
import { AppRegistry, type RootTag, StyleSheet, Text, View } from 'react-native';
import { MOSEL, VINEYARD_CREDIT, VINEYARD_GRID, VINEYARD_TILESETS } from '../../shared/ogcapi.ts';

const OPTIONS = { ...MOSEL, basemap: 'osm-positron', projection: 'mercator' };

const App = () => {
  // The vineyards added once the map is there
  const ready = (view: IsardMapViewHandle) => {
    const isard = view.module('isard');

    view.api
      .vectorTiles({
        style: {
          version: 8,
          sources: { vineyards: isard.ogcSource(VINEYARD_TILESETS, { tileMatrixSet: VINEYARD_GRID }) },
          layers: [
            {
              id: 'fills',
              type: 'fill',
              source: 'vineyards',
              'source-layer': 'vineyards',
              paint: { 'fill-color': '#7b2d5b', 'fill-opacity': 0.5 },
            },
            {
              id: 'outlines',
              type: 'line',
              source: 'vineyards',
              'source-layer': 'vineyards',
              paint: { 'line-color': '#3d0f2b', 'line-width': 1.5 },
            },
          ],
        },
        attribution: VINEYARD_CREDIT,
      })
      .vectors();
  };

  return (
    <View style={styles.screen}>
      <IsardMapView style={styles.map} options={OPTIONS} onReady={ready} />
      <View style={styles.sheet}>
        <Text style={styles.title}>The Moselle's vineyards, from tiles in UTM zone 32N</Text>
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
});

// The app's entry: in a React Native app, `index.js` registers it; on the web, React Native for Web runs it in the
// page's #root (an element, where React Native's types know only a native view's tag)
AppRegistry.registerComponent('OgcGrid', () => App);

const root = document.getElementById('root');

if (root) AppRegistry.runApplication('OgcGrid', { rootTag: root as unknown as RootTag, initialProps: {} });
