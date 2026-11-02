/**
 * OGC API - Features in a React Native app: the vineyards of Rhineland-Palatinate from an OGC API - Features service
 * (ldproxy's demonstration), read by isard in the page (`ogcFeatures`) and given back to the app as GeoJSON, the wine
 * region tapped asking for its vineyards only (a CQL2 filter); drawn as the view's layers, fills and outlines.
 */
import { IsardMapView, type IsardMapViewHandle, type MapLayer } from 'isard-react-native';
import { useMemo, useRef, useState } from 'react';
import { AppRegistry, Pressable, type RootTag, StyleSheet, Text, View } from 'react-native';
import { COLLECTION, REGIONS, VINEYARDS, WINE } from '../../shared/ogcapi.ts';

const OPTIONS = { center: [7.45, 49.85], zoom: 8.2, basemap: 'osm-positron', projection: 'mercator' };

/** A GeoJSON feature collection, as the page gives it back */
type Features = { type: 'FeatureCollection'; features: unknown[] };

const isFeatures = (value: unknown): value is Features =>
  typeof value === 'object' && value !== null && 'features' in value && Array.isArray(value.features);

const App = () => {
  const view = useRef<IsardMapViewHandle>(undefined);
  const [region, setRegion] = useState(REGIONS[0] ?? 'Mosel');
  const [vineyards, setVineyards] = useState<Features>();
  const layers = useMemo<MapLayer[]>(
    () =>
      vineyards
        ? [
            { id: 'fills', type: 'fills', data: vineyards, color: WINE, opacity: 0.45 },
            { id: 'outlines', type: 'lines', data: vineyards, color: WINE, width: 1 },
          ]
        : [],
    [vineyards],
  );

  /** The vineyards of a region, filtered by the server, read in the page */
  const show = (chosen: string) => {
    const page = view.current;

    setRegion(chosen);
    if (!page) return;
    page
      .valueOf(page.module('isard').ogcFeatures(VINEYARDS, COLLECTION, { filter: `region = '${chosen}'` }))
      .then((value) => {
        if (isFeatures(value)) setVineyards(value);
      })
      .catch(() => undefined);
  };

  return (
    <View style={styles.screen}>
      <IsardMapView
        style={styles.map}
        options={OPTIONS}
        layers={layers}
        onReady={(handle) => {
          view.current = handle;
          show(region);
        }}
      />
      <View style={styles.sheet}>
        <Text style={styles.title}>Vineyards of {region}</Text>
        <View style={styles.row}>
          {REGIONS.map((name) => (
            <Pressable key={name} style={[styles.button, name === region && styles.chosen]} onPress={() => show(name)}>
              <Text style={styles.label}>{name}</Text>
            </Pressable>
          ))}
        </View>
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
  row: { flexDirection: 'row', flexWrap: 'wrap', gap: 6, marginTop: 10 },
  button: { paddingVertical: 6, paddingHorizontal: 10, borderRadius: 8, backgroundColor: '#8a91a0' },
  chosen: { backgroundColor: WINE },
  label: { color: '#ffffff', fontSize: 13 },
});

// The app's entry: in a React Native app, `index.js` registers it; on the web, React Native for Web runs it in the
// page's #root (an element, where React Native's types know only a native view's tag)
AppRegistry.registerComponent('OgcFeatures', () => App);

const root = document.getElementById('root');

if (root) AppRegistry.runApplication('OgcFeatures', { rootTag: root as unknown as RootTag, initialProps: {} });
