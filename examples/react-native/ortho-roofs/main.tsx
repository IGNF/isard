/**
 * An ortho on the roofs in a React Native app: the IGN's orthophotos draped on the roofs of Bâtiments 3D (a beta)
 * around the Opéra, over the Plan IGN on the ground, through isard's API from the app (the view's `api`). The
 * orthophotos a raster layer off the ground (`ground: false`: drawn on the buildings only), its handle given to the
 * buildings' `drape`; buttons of React Native views lay it on the roofs, on every face, or nowhere (`setDrape`).
 */
import { IsardMapView, type IsardMapViewHandle, type IsardObject } from 'isard-react-native';
import { useEffect, useRef, useState } from 'react';
import { AppRegistry, Pressable, type RootTag, StyleSheet, Text, View } from 'react-native';

const OPTIONS = {
  center: [2.3322, 48.8705],
  zoom: 17.3,
  pitch: 55,
  bearing: -20,
  // The streets and the places on the ground, the photos on the roofs
  basemap: 'ign-plan',
  // The ground at its altitude (the IGN's RGE ALTI): the buildings' heights are altitudes
  terrain: { model: 'ign' },
};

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

  // The orthophotos and the buildings added by isard's API, once: the calls wait in order for the map
  useEffect(() => {
    const view = map.current;

    if (!view) return;

    const isard = view.module('isard');
    // Off the ground: drawn on the buildings it is draped on only
    const ortho = view.api.addRaster(
      isard.geoplateformeWmts('ORTHOIMAGERY.ORTHOPHOTOS', { format: 'image/jpeg', ground: false }),
    );
    const buildings = view.api.addTiles3d(isard.batiments3d({ color: '#d0d0d0', drape: { raster: ortho } }));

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
        <Text style={styles.title}>The orthophotos on the roofs</Text>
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
AppRegistry.registerComponent('OrthoRoofs', () => App);

const root = document.getElementById('root');

if (root) AppRegistry.runApplication('OrthoRoofs', { rootTag: root as unknown as RootTag, initialProps: {} });
