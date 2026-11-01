/**
 * A section box in a React Native app: buildingSMART's sample building (its architecture, its structure, its
 * ventilation), its garden and the terrain around it, IFC files read in the map's page by isard's `loadIfc` (web-ifc),
 * each placed by its own georeferencing, their storeys kept there as handles and given to the map without coming back
 * to the app; cut by a box (`setClipBox`). What lies inside the box is cut, all around it stays: from 1.5 m above the
 * floor up, the roof and the top of the walls taken away, the walls' sections filled; or what lies outside it, as a
 * BIM viewer's section box. Its handles size and move it. Standing inside (`setFirstPerson`), the eye looks all around,
 * up to the sky. All of it set once the map is ready (`onReady`).
 */
import { IsardMapView, type IsardMapViewHandle, type IsardObject } from 'isard-react-native';
import { useRef, useState } from 'react';
import { AppRegistry, Pressable, type RootTag, StyleSheet, Text, View } from 'react-native';

const FILES =
  'https://raw.githubusercontent.com/buildingSMART/Certification-datasets/main/IFC%204.0.2.1%20(IFC%204%20ADD2%20TC1)/Simple-Scene/';
/** The building's files and their storeys, and its garden and the terrain around it: the ground it stands on */
const DISCIPLINES: [file: string, storeys: number][] = [
  ['Building-Architecture', 2],
  ['Building-Structural', 2],
  ['Building-Hvac', 2],
  ['Building-Landscaping', 1],
  ['Infra-Landscaping', 1],
];
/** The building's map conversion: 1.3 m above the sea, its floor 3.55 m under it */
const ELEVATION = 1.3;

const OPTIONS = {
  center: [179.0801, -8.46221],
  zoom: 20.6,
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
  const place = useRef<IsardObject>(undefined);
  const [mode, setMode] = useState<Mode>('inside');
  const [eye, setEye] = useState<'map' | 'picking' | 'standing'>('map');

  /** The box over the building, along its walls, from 1.5 m above its floor to over its roof: a plan's cut */
  const cut = (chosen: Mode) => {
    const view = map.current;

    if (!view || !place.current) return;
    view.api.setClipBox(
      chosen === 'off'
        ? undefined
        : {
            position: view.get(place.current, 'lonLat'),
            altitude: ELEVATION - 3.55 + 1.5,
            altitudeReference: 'sea',
            size: [16, 20, 6],
            heading: view.get(place.current, 'heading'),
            cut: chosen,
            handles: true,
          },
    );
    setMode(chosen);
  };

  // The files read in the page and placed, each storey meshed there, once the map is there
  const ready = () => {
    const view = map.current;

    if (!view) return;
    DISCIPLINES.forEach(([name, storeys], i) => {
      const model = view.module('isard').loadIfc(`${FILES}${name}.ifc`);
      const placed = view.get(model, 'place');
      const instance = {
        lonLat: view.get(placed, 'lonLat'),
        heading: view.get(placed, 'heading'),
        altitude: view.get(placed, 'elevation'),
      };

      Array.from({ length: storeys }, (_, k) =>
        view.api.addModels({
          data: view.get(view.get(model, 'storeys'), String(k)).load(),
          instances: [instance],
          altitudeReference: 'sea',
        }),
      );
      if (i === 0) place.current = placed;
    });
    cut('inside');
  };

  // Standing inside: the next tap puts the eye there, 1.6 m above the floor, a drag turning it all around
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
          map.current?.api.setFirstPerson({ lonLat, height: ELEVATION - 3.55 + 1.6, bearing: OPTIONS.bearing });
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
