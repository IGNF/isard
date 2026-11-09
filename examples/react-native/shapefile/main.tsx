/**
 * A Shapefile in a React Native app: the communes around Lyon from the IGN's ADMIN EXPRESS, a zipped Shapefile in
 * Lambert-93, read by isard in the page (`loadShapefile`, reprojected from its `.prj`) and given back to the app as
 * GeoJSON, colored by their population through a ramp, outlined, named (`<IsardMapView>`'s `layers`).
 */
import { IsardMapView, type IsardMapViewHandle, type MapLayer, prop } from 'isard-react-native';
import { useMemo, useState } from 'react';
import { AppRegistry, type RootTag, StyleSheet, View } from 'react-native';

const OPTIONS = { center: [4.87, 45.79], zoom: 10.4, projection: 'mercator' };

/** The Shapefile next to the TypeScript example (the page is examples/react-native/shapefile/), as the WebView's page
 * reaches it */
const SHAPEFILE_URL = new URL('../../shapefile/communes-lyon.zip', globalThis.location?.href ?? 'http://localhost/')
  .href;

/** GeoJSON features, their properties as the Shapefile's columns name them */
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
    opacity: 0.6,
    ramp: [
      [0, '#fff5eb'],
      [5_000, '#fdbe85'],
      [20_000, '#fd8d3c'],
      [100_000, '#d94701'],
      [500_000, '#7f2704'],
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
    text: prop('nom_offici'),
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
  const [communes, setCommunes] = useState<Features>();
  const layers = useMemo(() => (communes ? layersOf(communes) : []), [communes]);

  // The Shapefile, read by isard in the page once and given back to the app as GeoJSON
  const ready = (view: IsardMapViewHandle) => {
    view
      .valueOf(view.module('isard/formats').loadShapefile(SHAPEFILE_URL))
      .then((value) => {
        if (isFeatures(value)) setCommunes(value);
      })
      .catch(() => undefined);
  };

  return (
    <View style={styles.screen}>
      <IsardMapView style={styles.map} options={OPTIONS} onReady={ready} layers={layers} />
    </View>
  );
};

const styles = StyleSheet.create({
  screen: { flex: 1 },
  map: { flex: 1 },
});

// The app's entry: in a React Native app, `index.js` registers it; on the web, React Native for Web runs it in the
// page's #root (an element, where React Native's types know only a native view's tag)
AppRegistry.registerComponent('Shapefile', () => App);

const root = document.getElementById('root');

if (root) AppRegistry.runApplication('Shapefile', { rootTag: root as unknown as RootTag, initialProps: {} });
