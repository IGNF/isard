/**
 * Globe IGN in a React Native app: the IGN's data on the globe. The orthophotos over the relief (RGE ALTI), PLAN IGN's
 * vector tiles drawn over them as geometry, not images (`vectors()`: its roads, water and lines stay vectors, sharp at
 * any zoom and pitch on the relief; its land fills, the buildings, the relief's and the parcels' layers left out) and
 * their labels, their buildings raised to their height wherever the map goes (`extrusions`, from the same vector
 * tiles); a scale, a minimap, the navigation buttons and a search of the Géoplateforme's places, through isard's API
 * from the app (the view's `api`, `make`).
 */
import { IsardMapView, type IsardMapViewHandle, js, prop, ref } from 'isard-react-native';
import { useEffect, useRef } from 'react';
import { AppRegistry, type RootTag, StyleSheet, View } from 'react-native';

const OPTIONS = { center: [2.351323, 48.856712], zoom: 15.5, pitch: 45, preset: 'ign-ortho-3d' };

// What PLAN IGN draws over the orthophotos: its lines, water and labels, not its land fills nor these layers
const OVER_ORTHO = js(`(layer) =>
  !['bati_surf', 'oro_', 'routier_ponc', 'parcellaire'].some((name) => layer['source-layer']?.includes(name)) &&
  layer.type !== 'background' &&
  (layer.type !== 'fill' || (layer['source-layer']?.includes('hydro') ?? false))`);

const App = () => {
  const map = useRef<IsardMapViewHandle>(null);

  // PLAN IGN and the controls, once: the calls wait in order for the map
  useEffect(() => {
    const view = map.current;

    if (!view) return;

    const { api } = view;
    const plan = api.vectorTiles({ style: ref('PLAN_STYLES.standard') });

    plan.vectors({ layers: OVER_ORTHO });
    // The buildings of the same tiles (bati_surf), at their height, under the labels
    plan.extrusions({
      height: prop('hauteur', 0),
      // The buildings: their surfaces without a height (cemeteries, sports grounds) left out
      filter: js('(p) => (p.hauteur ?? 0) > 0'),
      color: '#e4e1d8',
    });
    plan.labels({ layers: OVER_ORTHO });

    api.addControl(view.make('SearchControl'), 'top-right');
    api.addControl(view.make('NavigationControl', { visualizePitch: true }), 'top-right');
    api.addControl(view.make('ScaleControl'), 'bottom-left');
    api.addControl(view.make('MinimapControl'), 'bottom-right');
  }, []);

  return (
    <View style={styles.screen}>
      <IsardMapView ref={map} style={styles.map} options={OPTIONS} />
    </View>
  );
};

const styles = StyleSheet.create({
  screen: { flex: 1 },
  map: { flex: 1 },
});

// The app's entry: in a React Native app, `index.js` registers it; on the web, React Native for Web runs it in the
// page's #root (an element, where React Native's types know only a native view's tag)
AppRegistry.registerComponent('GlobeIgn', () => App);

const root = document.getElementById('root');

if (root) AppRegistry.runApplication('GlobeIgn', { rootTag: root as unknown as RootTag, initialProps: {} });
