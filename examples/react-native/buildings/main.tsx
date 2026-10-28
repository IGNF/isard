/**
 * Buildings in a React Native app: the BD TOPO's buildings of Saint-Mandé and Vincennes from the Géoplateforme (read
 * by isard's API from the app: the view's `module`), raised to their height and colored by it through a ramp
 * (`<IsardMapView>`'s `layers`: plain data, as the WebView takes them).
 */
import { IsardMapView, type IsardMapViewHandle, js, type MapLayer } from 'isard-react-native';
import { useEffect, useMemo, useRef, useState } from 'react';
import { AppRegistry, type RootTag, StyleSheet, View } from 'react-native';

const OPTIONS = {
  center: [2.4225, 48.8452],
  zoom: 16.4,
  pitch: 60,
  bearing: -25,
  basemap: 'ign-plan-grey-vector',
  projection: 'mercator',
};

/** GeoJSON features, their properties as the WFS gives them */
interface Features {
  type: 'FeatureCollection';
  features: { properties: Record<string, unknown> | null }[];
}

const isFeatures = (value: unknown): value is Features =>
  typeof value === 'object' && value !== null && 'features' in value && Array.isArray(value.features);

/** The buildings raised, colored by their height */
const layersOf = (buildings: Features): MapLayer[] => [
  {
    id: 'buildings',
    type: 'extrusions',
    data: buildings,
    // Up to their ridge under a roof of its height where the BD TOPO gives it, else to their eaves (isard's bdtopoRoofs)
    height: js('isard.bdtopoRoofs().height'),
    roof: js('isard.bdtopoRoofs().roof'),
    roofHeight: js('isard.bdtopoRoofs().roofHeight'),
    color: '#d9d6cc',
    ramp: [
      [0, '#fde0c5'],
      [12, '#f59e72'],
      [25, '#d0587e'],
      [45, '#6c2167'],
    ],
    values: buildings.features.map(({ properties }) =>
      typeof properties?.hauteur === 'number' ? properties.hauteur : null,
    ),
  },
];

const App = () => {
  const map = useRef<IsardMapViewHandle>(null);
  const [buildings, setBuildings] = useState<Features>();
  const layers = useMemo(() => (buildings ? layersOf(buildings) : []), [buildings]);

  // The buildings, read by isard in the page once and given back to the app as GeoJSON
  useEffect(() => {
    const view = map.current;

    if (!view) return;

    const wfs = view
      .module('isard/geoplateforme')
      .geoplateformeWfs('BDTOPO_V3:batiment', [2.414, 48.84, 2.432, 48.851]);

    view
      .valueOf(wfs)
      .then((value) => {
        if (isFeatures(value)) setBuildings(value);
      })
      .catch(() => undefined);
  }, []);

  return (
    <View style={styles.screen}>
      <IsardMapView ref={map} style={styles.map} options={OPTIONS} layers={layers} />
    </View>
  );
};

const styles = StyleSheet.create({
  screen: { flex: 1 },
  map: { flex: 1 },
});

// The app's entry: in a React Native app, `index.js` registers it; on the web, React Native for Web runs it in the
// page's #root (an element, where React Native's types know only a native view's tag)
AppRegistry.registerComponent('Buildings', () => App);

const root = document.getElementById('root');

if (root) AppRegistry.runApplication('Buildings', { rootTag: root as unknown as RootTag, initialProps: {} });
