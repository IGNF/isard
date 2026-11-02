/**
 * OGC API - Tiles in a React Native app: two collections' tilesets read from their metadata by isard in the page, their
 * Web Mercator one taken from each list: a mosaic of images over Daraa (a map tileset) as a raster layer
 * (`ogcMapTiles`), under its roads (a vector tileset) as the source of a MapLibre style (`ogcVectorSource`), drawn as
 * geometry; through isard's API from the app (the view's `api`, each call awaited in the page). CubeWerx's
 * demonstration, the OGC's testbed data.
 */
import { IsardMapView, type IsardMapViewHandle } from 'isard-react-native';
import { AppRegistry, type RootTag, StyleSheet, Text, View } from 'react-native';
import { MOSAIC_TILES, ROAD_TILES } from '../../shared/ogcapi.ts';

const OPTIONS = { center: [36.105, 32.615], zoom: 14, basemap: 'none', projection: 'mercator' };
const CREDIT = 'Daraa: OGC testbed data, CubeWerx';

const App = () => {
  // The mosaic and the roads added once the map is there
  const ready = (view: IsardMapViewHandle) => {
    const isard = view.module('isard');

    view.api.addRaster(isard.ogcMapTiles(MOSAIC_TILES, { attribution: CREDIT }));
    view.api
      .vectorTiles({
        style: {
          version: 8,
          sources: { roads: isard.ogcVectorSource(ROAD_TILES) },
          layers: [
            {
              id: 'roads',
              type: 'line',
              source: 'roads',
              'source-layer': 'TransportationGroundCrv',
              paint: { 'line-color': '#ffcc33', 'line-width': 2 },
            },
          ],
        },
        attribution: CREDIT,
      })
      .vectors();
  };

  return (
    <View style={styles.screen}>
      <IsardMapView style={styles.map} options={OPTIONS} onReady={ready} />
      <View style={styles.sheet}>
        <Text style={styles.title}>Daraa's mosaic and roads, from OGC API - Tiles</Text>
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
AppRegistry.registerComponent('OgcTiles', () => App);

const root = document.getElementById('root');

if (root) AppRegistry.runApplication('OgcTiles', { rootTag: root as unknown as RootTag, initialProps: {} });
