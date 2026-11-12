/**
 * Models along paths in a React Native app: Kenney's vans driving loops of a few blocks in the 8th arrondissement
 * (OpenStreetMap's streets) and people walking round the Arc de Triomphe, each along its path at the map's time
 * (`<IsardMapView>`'s `layers`: models whose instances have a `path`), turned along it, their animations played with
 * the clock (`animation`), the clock running its loop again and again (`play`, through isard's API from the app). Over
 * a 3D vector map: OpenFreeMap's Liberty style as geometry, its buildings raised (the arch among them), the trees,
 * lamps and street names.
 */
import { IsardMapView, type IsardMapViewHandle, type MapLayer, ref } from 'isard-react-native';
import { StyleSheet, View } from 'react-native';
import { CAMERA, CROWN, INSTANCES, LOOP, STRIDE, VAN, WALKER, WALKING, WHEELS } from '../../shared/model-paths.ts';
import { mount } from '../shared/mount.ts';

const OPTIONS = { ...CAMERA, time: 0, basemap: 'none' };
const LAYERS: MapLayer[] = [
  { id: 'vans', type: 'models', url: VAN, instances: INSTANCES, animation: WHEELS },
  { id: 'walkers', type: 'models', url: WALKER, instances: WALKING, animation: STRIDE },
];

const App = () => (
  <View style={styles.screen}>
    <IsardMapView
      style={styles.map}
      options={OPTIONS}
      layers={LAYERS}
      onReady={(view: IsardMapViewHandle) => {
        const tiles = view.api.vectorTiles({ style: ref('OPENFREEMAP_STYLES.liberty') });

        // The city as geometry: the buildings with roofs generated from their outlines, opaque; its trees, lamps, names
        tiles.vectors({ roofs: 'generated' }).setPaintProperty('building-3d', 'fill-extrusion-opacity', 1);
        tiles.trees({ colors: { crown: CROWN } });
        tiles.lamps();
        tiles.labels();
        view.api.play({ range: [0, LOOP], speed: 1 });
      }}
    />
  </View>
);

const styles = StyleSheet.create({
  screen: { flex: 1 },
  map: { flex: 1 },
});

mount('ModelPaths', App);
