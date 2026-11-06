/**
 * A photo thrown onto the scene in a React Native app: Robot8A's photo of the Hôtel de Ville of Paris (Panoramax, 2024,
 * CC BY-SA 4.0) thrown onto the BD TOPO's buildings (read by isard's API from the app: the view's `module`) from where
 * it was taken (`addProjectedImage` through isard's API from the app, its camera), on the front it shows and hidden
 * where the camera does not see.
 */
import { IsardMapView, type IsardMapViewHandle, js, type MapLayer } from 'isard-react-native';
import { useMemo, useState } from 'react';
import { AppRegistry, type RootTag, StyleSheet, View } from 'react-native';
import { AROUND, CAMERA, PHOTO, VIEW } from '../../shared/projected-image.ts';

const OPTIONS = { ...VIEW, basemap: 'ign-ortho', projection: 'mercator' };

/** GeoJSON features, as the WFS gives them */
interface Features {
  type: 'FeatureCollection';
  features: unknown[];
}

const isFeatures = (value: unknown): value is Features =>
  typeof value === 'object' && value !== null && 'features' in value && Array.isArray(value.features);

/** The buildings raised under their roofs (isard's bdtopoRoofs) */
const layersOf = (buildings: Features): MapLayer[] => [
  {
    id: 'buildings',
    type: 'extrusions',
    data: buildings,
    height: js('isard.bdtopoRoofs().height'),
    roof: js('isard.bdtopoRoofs().roof'),
    roofHeight: js('isard.bdtopoRoofs().roofHeight'),
    color: '#e8e2d4',
  },
];

const App = () => {
  const [buildings, setBuildings] = useState<Features>();
  const layers = useMemo(() => (buildings ? layersOf(buildings) : []), [buildings]);

  // The photo thrown from its camera; the buildings, read by isard in the page once and given back to the app
  const ready = (view: IsardMapViewHandle) => {
    void view.api.addProjectedImage({ image: PHOTO, camera: CAMERA });
    view
      .valueOf(view.module('isard/geoplateforme').geoplateformeWfs('BDTOPO_V3:batiment', AROUND))
      .then((value) => {
        if (isFeatures(value)) setBuildings(value);
      })
      .catch(() => undefined);
  };

  return (
    <View style={styles.screen}>
      <IsardMapView style={styles.map} options={OPTIONS} layers={layers} onReady={ready} />
    </View>
  );
};

const styles = StyleSheet.create({
  screen: { flex: 1 },
  map: { flex: 1 },
});

// The app's entry: in a React Native app, `index.js` registers it; on the web, React Native for Web runs it in the
// page's #root (an element, where React Native's types know only a native view's tag)
AppRegistry.registerComponent('ProjectedImage', () => App);

const root = document.getElementById('root');

if (root) AppRegistry.runApplication('ProjectedImage', { rootTag: root as unknown as RootTag, initialProps: {} });
