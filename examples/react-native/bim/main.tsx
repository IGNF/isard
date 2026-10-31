/**
 * A BIM building in a React Native app: a COLLADA model (iTowns' sample building, exported from Blender) read into a
 * glTF binary in the map's page (`loadCollada` of `isard/formats`: its meshes, its materials' colors and textures, its
 * up axis and unit) and set on the IGN's orthophotos and relief (`addModels`), turned to lie along the orthophoto's
 * building, through isard's API from the app (the view's `module` and `api`). Buttons of React Native views drape the
 * orthophotos on it (`setDrape`), a raster layer off the ground (`ground: false`: drawn on the model only): on its
 * roofs, on every face, or nowhere.
 */
import { IsardMapView, type IsardMapViewHandle, type IsardObject } from 'isard-react-native';
import { useEffect, useRef, useState } from 'react';
import { AppRegistry, Pressable, type RootTag, StyleSheet, Text, View } from 'react-native';

const BUILDING = 'https://raw.githubusercontent.com/iTowns/iTowns2-sample-data/master/models/collada/building.dae';

const OPTIONS = {
  center: [4.2165, 44.8441],
  zoom: 18.2,
  pitch: 60,
  bearing: 180,
  basemap: 'ign-ortho',
  terrain: 'ign',
};

/** What each button drapes: nothing, the faces looking up, every face */
type Faces = 'none' | 'up' | 'all';
const BUTTONS: [Faces, string][] = [
  ['none', 'None'],
  ['up', 'Roofs'],
  ['all', 'All faces'],
];

const App = () => {
  const map = useRef<IsardMapViewHandle>(null);
  const layers = useRef<{ ortho: IsardObject; building: IsardObject }>(undefined);
  const [faces, setFaces] = useState<Faces>('none');

  // The building read and set by isard's API, once: the calls wait in order for the map
  useEffect(() => {
    const view = map.current;

    if (!view) return;

    // The glTF read in the page, kept there: its handle passed on
    const data = view.module('isard/formats').loadCollada(BUILDING);

    // On the ground under it, turned 36° and a fifth larger, as iTowns' example sets it
    const building = view.api.addModels({ data, instances: [{ lonLat: [4.2165, 44.844], heading: 36, scale: 1.2 }] });
    // Off the ground: drawn on the model it is draped on only
    const ortho = view.api.addRaster(
      view.module('isard').geoplateformeWmts('ORTHOIMAGERY.ORTHOPHOTOS', { format: 'image/jpeg', ground: false }),
    );

    layers.current = { ortho, building };
  }, []);

  const choose = (chosen: Faces) => {
    const { ortho, building } = layers.current ?? {};

    if (!ortho || !building) return;
    building.setDrape(chosen === 'none' ? undefined : { raster: ortho, faces: chosen });
    setFaces(chosen);
  };

  return (
    <View style={styles.screen}>
      <IsardMapView ref={map} style={styles.map} options={OPTIONS} />
      <View style={styles.sheet}>
        <Text style={styles.title}>The orthophotos draped on the building</Text>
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
AppRegistry.registerComponent('Bim', () => App);

const root = document.getElementById('root');

if (root) AppRegistry.runApplication('Bim', { rootTag: root as unknown as RootTag, initialProps: {} });
