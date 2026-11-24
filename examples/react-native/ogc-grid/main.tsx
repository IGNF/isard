/**
 * Vector tiles in another grid in a React Native app (#252): Cologne's land use from North Rhine-Westphalia's cadastre,
 * an OGC API - Tiles tileset in UTM zone 32N (`ogcSource(url, { tileMatrixSet })`, read by isard in the page), redrawn as Web Mercator tiles by the
 * map's workers; through isard's API from the app (the view's `api`).
 */
import { IsardMapView, type IsardMapViewHandle } from 'isard-react-native';
import { StyleSheet, Text, View } from 'react-native';
import { COLOGNE, LAND_USE_GRID, LAND_USE_LAYERS, LAND_USE_TILESETS, NRW_CREDIT } from '../../shared/ogcapi.ts';
import { mount } from '../shared/mount.ts';

const OPTIONS = { ...COLOGNE, basemap: 'osm-positron', projection: 'mercator' };

const App = () => {
  // The land use added once the map is there
  const ready = (view: IsardMapViewHandle) => {
    const isard = view.module('isard');

    view.api
      .vectorTiles({
        style: {
          version: 8,
          sources: { cadastre: isard.ogcSource(LAND_USE_TILESETS, { tileMatrixSet: LAND_USE_GRID }) },
          layers: LAND_USE_LAYERS,
        },
        attribution: NRW_CREDIT,
      })
      .vectors();
  };

  return (
    <View style={styles.screen}>
      <IsardMapView style={styles.map} options={OPTIONS} onReady={ready} />
      <View style={styles.sheet}>
        <Text style={styles.title}>Cologne's land use, from tiles in UTM zone 32N</Text>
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

mount('OgcGrid', App);
