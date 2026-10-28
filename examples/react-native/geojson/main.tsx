/**
 * GeoJSON layers in a React Native app: the communes of Paris and its suburbs from the Géoplateforme (ADMIN EXPRESS,
 * read by isard's API from the app: the view's `module`), colored by population through a ramp of values, outlined,
 * named (`<IsardMapView>`'s `layers`: plain data, as the WebView takes them); the commune tapped named in a sheet of
 * React Native views.
 */
import { IsardMapView, type IsardMapViewHandle, type MapFeature, type MapLayer, prop } from 'isard-react-native';
import { useEffect, useMemo, useRef, useState } from 'react';
import { AppRegistry, type RootTag, StyleSheet, Text, View } from 'react-native';

const OPTIONS = { center: [2.39, 48.84], zoom: 10.6, projection: 'mercator' };

/** GeoJSON features, their properties as the WFS gives them */
interface Features {
  type: 'FeatureCollection';
  features: { properties: Record<string, unknown> | null }[];
}

const isFeatures = (value: unknown): value is Features =>
  typeof value === 'object' && value !== null && 'features' in value && Array.isArray(value.features);

/** The map's layers: the communes filled, outlined, named */
const layersOf = (communes: Features): MapLayer[] => [
  {
    id: 'communes',
    type: 'fills',
    data: communes,
    color: '#999',
    opacity: 0.55,
    ramp: [
      [0, '#f7fbff'],
      [20_000, '#9ecae1'],
      [60_000, '#3182bd'],
      [150_000, '#08306b'],
    ],
    // One value per feature, colored by the ramp
    values: communes.features.map(({ properties }) =>
      typeof properties?.population === 'number' ? properties.population : null,
    ),
  },
  {
    id: 'outlines',
    type: 'lines',
    data: communes,
    color: '#fff',
    width: [
      [9, 0.5],
      [14, 2],
    ],
  },
  {
    id: 'names',
    type: 'symbols',
    data: communes,
    text: prop('nom_officiel'),
    size: [
      [10, 10],
      [14, 14],
    ],
    color: '#1d2433',
    haloColor: '#fff',
    haloWidth: 1.5,
    minZoom: 10.5,
  },
];

const App = () => {
  const map = useRef<IsardMapViewHandle>(null);
  const [communes, setCommunes] = useState<Features>();
  const [picked, setPicked] = useState<MapFeature>();
  const layers = useMemo(() => (communes ? layersOf(communes) : []), [communes]);

  // The communes, read by isard in the page once and given back to the app as GeoJSON
  useEffect(() => {
    const view = map.current;

    if (!view) return;

    const wfs = view
      .module('isard/geoplateforme')
      .geoplateformeWfs('ADMINEXPRESS-COG.LATEST:commune', [2.15, 48.72, 2.62, 48.95]);

    view
      .valueOf(wfs)
      .then((value) => {
        if (isFeatures(value)) setCommunes(value);
      })
      .catch(() => undefined);
  }, []);

  const population = picked?.properties.population;

  return (
    <View style={styles.screen}>
      <IsardMapView
        ref={map}
        style={styles.map}
        options={OPTIONS}
        layers={layers}
        onClick={({ feature }) => setPicked(feature)}
      />
      <View style={styles.sheet}>
        <Text style={styles.title}>{picked ? String(picked.properties.nom_officiel) : 'Tap a commune'}</Text>
        {typeof population === 'number' && (
          <Text style={styles.detail}>{population.toLocaleString('en')} inhabitants</Text>
        )}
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
  title: { fontSize: 16, fontWeight: '600', color: '#1d2433' },
  detail: { marginTop: 2, color: '#5b6475', fontVariant: ['tabular-nums'] },
});

// The app's entry: in a React Native app, `index.js` registers it; on the web, React Native for Web runs it in the
// page's #root (an element, where React Native's types know only a native view's tag)
AppRegistry.registerComponent('Geojson', () => App);

const root = document.getElementById('root');

if (root) AppRegistry.runApplication('Geojson', { rootTag: root as unknown as RootTag, initialProps: {} });
