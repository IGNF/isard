/**
 * OGC API - Features in a React Native app: the municipalities of a district of North Rhine-Westphalia from an OGC
 * API - Features service (the Land's cadastre, Geobasis NRW), read by isard in the page (`ogcFeatures`) and given back
 * to the app as GeoJSON, the district tapped asking for its municipalities only (a CQL2 filter); drawn as the view's
 * layers, fills and outlines.
 */
import { IsardMapView, type IsardMapViewHandle, type MapLayer } from 'isard-react-native';
import { useMemo, useRef, useState } from 'react';
import { Pressable, StyleSheet, Text, View } from 'react-native';
import { COLLECTION, DISTRICTS, MUNICIPALITY_COLOR, municipalitiesOf, NRW, NRW_CADASTRE } from '../../shared/ogcapi.ts';
import { mount } from '../shared/mount.ts';

const OPTIONS = { ...NRW, basemap: 'osm-positron', projection: 'mercator' };

/** A GeoJSON feature collection, as the page gives it back */
type Features = { type: 'FeatureCollection'; features: unknown[] };

const isFeatures = (value: unknown): value is Features =>
  typeof value === 'object' && value !== null && 'features' in value && Array.isArray(value.features);

const App = () => {
  const view = useRef<IsardMapViewHandle>(undefined);
  const [district, setDistrict] = useState(DISTRICTS[0] ?? 'Hochsauerlandkreis');
  const [municipalities, setMunicipalities] = useState<Features>();
  const layers = useMemo<MapLayer[]>(
    () =>
      municipalities
        ? [
            { id: 'fills', type: 'fills', data: municipalities, color: MUNICIPALITY_COLOR, opacity: 0.45 },
            { id: 'outlines', type: 'lines', data: municipalities, color: MUNICIPALITY_COLOR, width: 1 },
          ]
        : [],
    [municipalities],
  );

  /** The municipalities of a district, filtered by the server, read in the page */
  const show = (chosen: string) => {
    const page = view.current;

    setDistrict(chosen);
    if (!page) return;
    page
      .valueOf(page.module('isard').ogcFeatures(NRW_CADASTRE, COLLECTION, { filter: municipalitiesOf(chosen) }))
      .then((value) => {
        if (isFeatures(value)) setMunicipalities(value);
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
          show(district);
        }}
      />
      <View style={styles.sheet}>
        <Text style={styles.title}>Municipalities of {district}</Text>
        <View style={styles.row}>
          {DISTRICTS.map((name) => (
            <Pressable
              key={name}
              style={[styles.button, name === district && styles.chosen]}
              onPress={() => show(name)}
            >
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
  chosen: { backgroundColor: MUNICIPALITY_COLOR },
  label: { color: '#ffffff', fontSize: 13 },
});

mount('OgcFeatures', App);
