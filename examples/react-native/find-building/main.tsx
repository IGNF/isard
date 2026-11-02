/**
 * Find a building in a React Native app: an address typed in a React Native field, its places from the Géoplateforme's
 * completion (`geoplateformeGeocode`, run by isard in the page), the building at the place tapped found in the BD TOPO
 * (its WFS around the place, given back to the app as GeoJSON), framed from its ground to its roof (`fitBounds` with a
 * box in space, its altitudes raised by the geoid in the page: `js`), the tiles of Bâtiments 3D over it loaded to their
 * finest level (`refine`), the building found in them by its BD TOPO id (`find`) and colored (`featureColor`). The
 * calls are messages run in order in the page, each awaited.
 */
import { IsardMapView, type IsardMapViewHandle, type IsardObject, js } from 'isard-react-native';
import { useRef, useState } from 'react';
import { AppRegistry, Pressable, type RootTag, StyleSheet, Text, TextInput, View } from 'react-native';
import { around, type Building, buildingsOf, HIGHLIGHT, nearest } from '../../shared/buildings.ts';

const OPTIONS = {
  center: [2.3317, 48.8708],
  zoom: 15.6,
  pitch: 50,
  bearing: -20,
  basemap: 'ign-plan',
  // The ground at its altitude (the IGN's RGE ALTI): the buildings' heights are altitudes
  terrain: { model: 'ign' },
};

/** A place of the completion, as the page gives it back */
interface Place {
  label: string;
  lonLat: [number, number];
}

const isPlace = (value: unknown): value is Place =>
  typeof value === 'object' &&
  value !== null &&
  'label' in value &&
  typeof value.label === 'string' &&
  'lonLat' in value &&
  Array.isArray(value.lonLat) &&
  value.lonLat.length === 2 &&
  value.lonLat.every((v: unknown) => typeof v === 'number');

const App = () => {
  const page = useRef<{ view: IsardMapViewHandle; layer: IsardObject }>(undefined);
  const [text, setText] = useState('');
  const [places, setPlaces] = useState<Place[]>([]);
  const [status, setStatus] = useState('');

  // Bâtiments 3D added once the map is there
  const ready = (view: IsardMapViewHandle) => {
    page.current = { view, layer: view.api.addTiles3d(view.module('isard').batiments3d({ color: '#d0d0d0' })) };
  };

  // The places matching what is typed, asked of the page
  const type = (typed: string) => {
    const view = page.current?.view;

    setText(typed);
    if (!view || typed.trim().length < 3) {
      setPlaces([]);

      return;
    }
    view
      .valueOf(view.module('isard').geoplateformeGeocode(typed, { count: 5 }))
      .then((found) => {
        if (Array.isArray(found)) setPlaces(found.filter(isPlace));
      })
      .catch(() => undefined);
  };

  /** Frames the building at a place, loads its tiles to their finest level, then finds and colors it: its box in
   * heights above the ellipsoid, its altitudes (NGF-IGN69) raised by the geoid's height there */
  const frame = ({ cleabs, use, height, bounds, ground, roof }: Building, [lon, lat]: [number, number]) => {
    const { view, layer } = page.current ?? {};

    if (!view || !layer) return;

    const geoid = `map.geoidHeight([${lon}, ${lat}])`;
    const box = { bounds, bottom: js(`${ground} + ${geoid}`), top: js(`${roof} + ${geoid}`) };
    const isIt = `(properties) => properties.cleabs === ${JSON.stringify(cleabs)}`;
    const about = `${use}, ${height.toFixed(0)} m`;

    setStatus(`${about}: loading its tiles…`);
    view.api.fitBounds(box, { pitch: 55, padding: 80, fly: true });
    layer.refine(box);
    layer.setStyle({ featureColor: js(`(properties) => ((${isIt})(properties) ? '${HIGHLIGHT}' : undefined)`) });
    view
      .valueOf(layer.find(js(isIt)))
      .then((feature) => setStatus(`${about}: ${feature ? 'found' : 'not'} in Bâtiments 3D.`))
      .catch((error: unknown) => setStatus(String(error)));
  };

  /** The building at a place: the BD TOPO's around it, read in the page, the nearest */
  const show = ({ label, lonLat }: Place) => {
    const view = page.current?.view;

    if (!view) return;
    setText(label);
    setPlaces([]);
    setStatus('Looking for the building…');
    view
      .valueOf(view.module('isard').geoplateformeWfs('BDTOPO_V3:batiment', around(lonLat)))
      .then((collection) => {
        const building = nearest(buildingsOf(collection), lonLat);

        if (building) frame(building, lonLat);
        else setStatus('No building of the BD TOPO there.');
      })
      .catch((error: unknown) => setStatus(String(error)));
  };

  return (
    <View style={styles.screen}>
      <IsardMapView style={styles.map} options={OPTIONS} onReady={ready} />
      <View style={styles.sheet}>
        <Text style={styles.title}>Find a building</Text>
        <TextInput
          style={styles.input}
          value={text}
          placeholder="12 rue de la Paix, Paris"
          autoCorrect={false}
          onChangeText={type}
        />
        {places.map((place) => (
          <Pressable key={place.label} style={styles.place} onPress={() => show(place)}>
            <Text style={styles.label}>{place.label}</Text>
          </Pressable>
        ))}
        {status ? <Text style={styles.note}>{status}</Text> : null}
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
  input: {
    marginTop: 8,
    paddingVertical: 6,
    paddingHorizontal: 8,
    borderRadius: 8,
    borderWidth: 1,
    borderColor: '#ccd1da',
    fontSize: 14,
  },
  place: { paddingVertical: 6 },
  label: { color: '#1d2433', fontSize: 13 },
  note: { color: '#5b6372', fontSize: 12, marginTop: 8 },
});

// The app's entry: in a React Native app, `index.js` registers it; on the web, React Native for Web runs it in the
// page's #root (an element, where React Native's types know only a native view's tag)
AppRegistry.registerComponent('FindBuilding', () => App);

const root = document.getElementById('root');

if (root) AppRegistry.runApplication('FindBuilding', { rootTag: root as unknown as RootTag, initialProps: {} });
