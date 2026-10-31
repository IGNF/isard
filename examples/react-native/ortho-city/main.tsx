/**
 * An ortho on the city's roofs in a React Native app: the IGN's orthophotos draped on the roofs of the buildings of
 * OpenFreeMap's Liberty, drawn as geometry (`vectors()`), around the Louvre, through isard's API from the app (the
 * view's `api`). The orthophotos a raster layer off the ground (`ground: false`: drawn on the buildings only), its
 * handle given to the buildings' `drape`; buttons of React Native views lay it on the roofs, on every face, or nowhere
 * (`setDrape`).
 */
import { IsardMapView, type IsardMapViewHandle, type IsardObject, ref } from 'isard-react-native';
import { useEffect, useRef, useState } from 'react';
import { AppRegistry, Pressable, type RootTag, StyleSheet, Text, View } from 'react-native';

const OPTIONS = { center: [2.3376, 48.8606], zoom: 16.8, pitch: 55, bearing: 30, basemap: 'none' };

/** What each button drapes: the roofs, every face, nothing */
type Faces = 'up' | 'all' | 'none';
const BUTTONS: [Faces, string][] = [
  ['up', 'Roofs'],
  ['all', 'All faces'],
  ['none', 'None'],
];

const App = () => {
  const map = useRef<IsardMapViewHandle>(null);
  const layers = useRef<{ ortho: IsardObject; buildings: IsardObject }>(undefined);
  const [faces, setFaces] = useState<Faces>('up');

  // The orthophotos and the city added by isard's API, once: the calls wait in order for the map
  useEffect(() => {
    const view = map.current;

    if (!view) return;

    const isard = view.module('isard');
    // Off the ground: drawn on the buildings it is draped on only
    const ortho = view.api.addRaster(
      isard.geoplateformeWmts('ORTHOIMAGERY.ORTHOPHOTOS', { format: 'image/jpeg', ground: false }),
    );
    const tiles = view.api.vectorTiles({ style: ref('OPENFREEMAP_STYLES.liberty') });
    // The buildings with roofs generated from their outlines (the tiles have no roof shapes), the photos on them
    const buildings = tiles.vectors({ roofs: 'generated', drape: { raster: ortho } });

    // The buildings opaque: the style's let the streets and their labels show through them
    buildings.setPaintProperty('building-3d', 'fill-extrusion-opacity', 1);
    tiles.labels();
    layers.current = { ortho, buildings };
  }, []);

  const choose = (chosen: Faces) => {
    const { ortho, buildings } = layers.current ?? {};

    if (!ortho || !buildings) return;
    buildings.setDrape(chosen === 'none' ? undefined : { raster: ortho, faces: chosen });
    setFaces(chosen);
  };

  return (
    <View style={styles.screen}>
      <IsardMapView ref={map} style={styles.map} options={OPTIONS} />
      <View style={styles.sheet}>
        <Text style={styles.title}>The orthophotos on the city's roofs</Text>
        <View style={styles.row}>
          {BUTTONS.map(([name, label]) => (
            <Pressable key={name} style={[styles.button, faces === name && styles.chosen]} onPress={() => choose(name)}>
              <Text style={styles.label}>{label}</Text>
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
  row: { flexDirection: 'row', gap: 6, marginTop: 10 },
  button: { paddingVertical: 6, paddingHorizontal: 12, borderRadius: 8, backgroundColor: '#8a91a0' },
  chosen: { backgroundColor: '#1d2433' },
  label: { color: '#ffffff', fontSize: 13 },
});

// The app's entry: in a React Native app, `index.js` registers it; on the web, React Native for Web runs it in the
// page's #root (an element, where React Native's types know only a native view's tag)
AppRegistry.registerComponent('OrthoCity', () => App);

const root = document.getElementById('root');

if (root) AppRegistry.runApplication('OrthoCity', { rootTag: root as unknown as RootTag, initialProps: {} });
