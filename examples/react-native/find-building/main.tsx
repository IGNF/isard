/**
 * Find a building in a React Native app: the tallest buildings around the Opéra found by their attributes in the BD
 * TOPO (its WFS read by isard in the page, given back to the app as GeoJSON), listed in React Native views. A tap on
 * one frames it from its ground to its roof (`fitBounds` with a box in space, its altitudes raised by the geoid in the
 * page: `js`), loads the tiles of Bâtiments 3D over it to their finest level (`refine`), finds it there by its BD TOPO
 * id (`find`) and colors it (`featureColor`). The calls are messages run in order in the page, each awaited.
 */
import { IsardMapView, type IsardMapViewHandle, type IsardObject, js } from 'isard-react-native';
import { useRef, useState } from 'react';
import { AppRegistry, Pressable, type RootTag, ScrollView, StyleSheet, Text, View } from 'react-native';
import { DISTRICT, HIGHLIGHT, type Tall, tallestOf } from '../../shared/tallest.ts';

const OPTIONS = {
  center: [2.3317, 48.8708],
  zoom: 15.6,
  pitch: 50,
  bearing: -20,
  basemap: 'ign-plan',
  // The ground at its altitude (the IGN's RGE ALTI): the buildings' heights are altitudes
  terrain: { model: 'ign' },
};

const App = () => {
  const page = useRef<{ view: IsardMapViewHandle; layer: IsardObject }>(undefined);
  const [found, setFound] = useState<Tall[]>([]);
  const [status, setStatus] = useState('Loading the BD TOPO…');

  // Bâtiments 3D added, and the BD TOPO's buildings read in the page, once the map is there
  const ready = (view: IsardMapViewHandle) => {
    const isard = view.module('isard');

    page.current = { view, layer: view.api.addTiles3d(isard.batiments3d({ color: '#d0d0d0' })) };
    view
      .valueOf(isard.geoplateformeWfs('BDTOPO_V3:batiment', DISTRICT))
      .then((collection) => {
        const tallest = tallestOf(collection, 12);

        setFound(tallest);
        setStatus(`${tallest.length} buildings: tap one.`);
      })
      .catch((error: unknown) => setStatus(String(error)));
  };

  /** Frames a building, loads its tiles to their finest level, then finds and colors it: its box in heights above the
   * ellipsoid, its altitudes (NGF-IGN69) raised by the geoid's height there */
  const show = ({ cleabs, bounds: [west, south, east, north], ground, roof }: Tall) => {
    const { view, layer } = page.current ?? {};

    if (!view || !layer) return;

    const geoid = `map.geoidHeight([${(west + east) / 2}, ${(south + north) / 2}])`;
    const box = {
      bounds: [west, south, east, north],
      bottom: js(`${ground} + ${geoid}`),
      top: js(`${roof} + ${geoid}`),
    };
    const isIt = `(properties) => properties.cleabs === ${JSON.stringify(cleabs)}`;

    setStatus('Loading its tiles…');
    view.api.fitBounds(box, { pitch: 55, padding: 80, fly: true });
    layer.refine(box);
    layer.setStyle({ featureColor: js(`(properties) => ((${isIt})(properties) ? '${HIGHLIGHT}' : undefined)`) });
    view
      .valueOf(layer.find(js(isIt)))
      .then((feature) => setStatus(feature ? 'Found in Bâtiments 3D.' : 'Not in Bâtiments 3D.'))
      .catch((error: unknown) => setStatus(String(error)));
  };

  return (
    <View style={styles.screen}>
      <IsardMapView style={styles.map} options={OPTIONS} onReady={ready} />
      <View style={styles.sheet}>
        <Text style={styles.title}>Find a building</Text>
        <ScrollView style={styles.list}>
          {found.map((building) => (
            <Pressable key={building.cleabs} style={styles.row} onPress={() => show(building)}>
              <Text style={styles.label}>{building.use}</Text>
              <Text style={styles.label}>{building.height.toFixed(0)} m</Text>
            </Pressable>
          ))}
        </ScrollView>
        <Text style={styles.note}>{status}</Text>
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
  list: { maxHeight: 180, marginTop: 8 },
  row: { flexDirection: 'row', justifyContent: 'space-between', paddingVertical: 6 },
  label: { color: '#1d2433', fontSize: 13 },
  note: { color: '#5b6372', fontSize: 12, marginTop: 8 },
});

// The app's entry: in a React Native app, `index.js` registers it; on the web, React Native for Web runs it in the
// page's #root (an element, where React Native's types know only a native view's tag)
AppRegistry.registerComponent('FindBuilding', () => App);

const root = document.getElementById('root');

if (root) AppRegistry.runApplication('FindBuilding', { rootTag: root as unknown as RootTag, initialProps: {} });
