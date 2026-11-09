/**
 * A section box in a React Native app: the KIT's FZK-Haus, a house of two storeys under a gabled roof, its IFC file
 * read in the map's page by isard's `loadIfc` (web-ifc), its storeys kept there as handles and given to the map without
 * coming back to the app, set on its plot in Karlsruhe; cut by a volume (`setClipVolume`), here a box. What lies inside
 * it is cut, all around it stays: from 1.2 m above the ground floor up, the roof and the attic taken away, the walls'
 * sections filled; or what lies outside it, as a BIM viewer's section box. Its handles size and move it. Standing
 * inside (`setFirstPerson`), the eye looks all around, up to the sky. All of it set once the map is ready (`onReady`).
 */
import { IsardMapView, type IsardMapViewHandle } from 'isard-react-native';
import { useRef, useState } from 'react';
import { AppRegistry, Pressable, type RootTag, StyleSheet, Text, View } from 'react-native';

const HOUSE = 'https://raw.githubusercontent.com/ThatOpen/engine_web-ifc/main/tests/ifcfiles/public/AC20-FZK-Haus.ifc';
/** Its site: where its origin stands, its true north (degrees clockwise from north) */
const ORIGIN: [number, number] = [8.436539, 49.100435];
const HEADING = -50;
/** Its storeys: the plot, the ground floor, the attic and the roof */
const STOREYS = 3;
/** The house's middle: 11.9 m east and 1.75 m north of the file's origin, at a corner of its plot */
const MIDDLE: [number, number] = [
  ORIGIN[0] + 11.9 / (111320 * Math.cos((ORIGIN[1] * Math.PI) / 180)),
  ORIGIN[1] + 1.75 / 110574,
];

const OPTIONS = {
  center: [8.43668, 49.10044],
  zoom: 20.4,
  pitch: 55,
  bearing: 20,
  maxPitch: 85,
  basemap: 'osm-liberty',
};

type Mode = 'inside' | 'outside' | 'off';
const BUTTONS: [Mode, string][] = [
  ['inside', 'Cut inside'],
  ['outside', 'Keep inside'],
  ['off', 'Off'],
];

const App = () => {
  const map = useRef<IsardMapViewHandle>(null);
  const [mode, setMode] = useState<Mode>('inside');
  const [eye, setEye] = useState<'map' | 'picking' | 'standing'>('map');
  const [orthographic, setOrthographic] = useState(false);

  // Through parallel rays: the walls' sections as on a plan, without vanishing lines
  const project = () => {
    map.current?.api.setOrthographic(!orthographic);
    setOrthographic(!orthographic);
  };

  /** A box over the house, along its walls, from 1.2 m above its ground floor to over its roof: a plan's cut (a cylinder:
   * `shape: 'cylinder'` and a `radius`; a plot: `shape: 'polygon'` and its `polygon`) */
  const cut = (chosen: Mode) => {
    const view = map.current;

    if (!view) return;
    view.api.setClipVolume(
      chosen === 'off'
        ? undefined
        : {
            shape: 'box',
            position: MIDDLE,
            altitude: 1.2,
            width: 14,
            length: 12,
            height: 7,
            heading: HEADING,
            cut: chosen,
            handles: true,
          },
    );
    setMode(chosen);
  };

  // The house read in the page, each storey meshed there, once the map is there
  const ready = () => {
    const view = map.current;

    if (!view) return;

    const model = view.module('isard').loadIfc(HOUSE);

    Array.from({ length: STOREYS }, (_, k) =>
      view.api.addModels({
        data: view.get(view.get(model, 'storeys'), String(k)).load(),
        instances: [{ lonLat: ORIGIN, heading: HEADING }],
      }),
    );
    cut('inside');
  };

  // Standing inside: the next tap puts the eye there, 1.6 m above the ground floor, a drag turning it all around
  const stand = () => {
    if (eye === 'map') {
      setEye('picking');

      return;
    }
    map.current?.api.setFirstPerson(undefined);
    setEye('map');
  };

  return (
    <View style={styles.screen}>
      <IsardMapView
        ref={map}
        style={styles.map}
        options={OPTIONS}
        onReady={ready}
        onClick={({ lonLat }) => {
          if (eye !== 'picking' || !lonLat) return;
          map.current?.api.setFirstPerson({ lonLat, height: 1.6, bearing: OPTIONS.bearing });
          setEye('standing');
        }}
      />
      <View style={styles.sheet}>
        <Text style={styles.title}>A section box</Text>
        <View style={styles.row}>
          {BUTTONS.map(([name, label]) => (
            <Pressable key={name} style={[styles.button, mode === name && styles.chosen]} onPress={() => cut(name)}>
              <Text style={styles.label}>{label}</Text>
            </Pressable>
          ))}
          <Pressable style={[styles.button, eye !== 'map' && styles.chosen]} onPress={stand}>
            <Text style={styles.label}>
              {{ map: 'Stand inside', picking: 'Tap where to stand', standing: 'Back' }[eye]}
            </Text>
          </Pressable>
          <Pressable style={[styles.button, orthographic && styles.chosen]} onPress={project}>
            <Text style={styles.label}>Orthographic</Text>
          </Pressable>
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
  row: { flexDirection: 'row', flexWrap: 'wrap', gap: 6, marginTop: 10 },
  button: { paddingVertical: 6, paddingHorizontal: 12, borderRadius: 8, backgroundColor: '#8a91a0' },
  chosen: { backgroundColor: '#1d2433' },
  label: { color: '#ffffff', fontSize: 13 },
});

// The app's entry: in a React Native app, `index.js` registers it; on the web, React Native for Web runs it in the
// page's #root (an element, where React Native's types know only a native view's tag)
AppRegistry.registerComponent('SectionBox', () => App);

const root = document.getElementById('root');

if (root) AppRegistry.runApplication('SectionBox', { rootTag: root as unknown as RootTag, initialProps: {} });
