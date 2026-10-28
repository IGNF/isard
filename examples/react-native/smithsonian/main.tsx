/**
 * A museum piece in a React Native app: the Space Shuttle Discovery as the Smithsonian scanned it (Smithsonian 3D, CC0:
 * a Draco-compressed GLB of 150,000 triangles and textures 2048 pixels across, next to the TypeScript example), at full
 * size on the apron of the Steven F. Udvar-Hazy Center, in Virginia, whose hangar keeps it; the museum and its
 * surroundings from OpenFreeMap's Liberty style as geometry (`vectors()`), in the light of a spring afternoon, through
 * isard's API from the app (the view's `api`). The shuttle under the cursor is told in a sheet of React Native views.
 */
import { IsardMapView, type IsardMapViewHandle, ref } from 'isard-react-native';
import { useEffect, useRef, useState } from 'react';
import { AppRegistry, type RootTag, StyleSheet, Text, View } from 'react-native';

/** The scan next to the TypeScript example, by its URL from this page (the map's page reads it against it) */
const DISCOVERY = '../../smithsonian/discovery.glb';

const OPTIONS = {
  center: [-77.44258, 38.91236],
  zoom: 19,
  pitch: 64,
  bearing: -35,
  basemap: 'none',
  projection: 'mercator',
  // A spring afternoon in Virginia: the shuttle's shadow on the apron
  sun: { date: new Date('2026-04-12T19:00:00Z') },
};

/** A hover with the shuttle under the cursor */
const isHit = (event: unknown): boolean =>
  typeof event === 'object' && event !== null && 'hit' in event && typeof event.hit === 'object' && event.hit !== null;

const App = () => {
  const map = useRef<IsardMapViewHandle>(null);
  const [hovered, setHovered] = useState(false);

  // The museum and the shuttle drawn by isard's API, once: the calls wait in order for the map
  useEffect(() => {
    const api = map.current?.api;

    if (!api) return;

    const tiles = api.vectorTiles({ style: ref('OPENFREEMAP_STYLES.liberty') });

    tiles.vectors({ roofs: 'generated' });
    tiles.labels();

    // The scan stands on its belly along its z axis: pitched up a quarter turn, its nose to the north-east
    api.addModels({ url: DISCOVERY, instances: [{ lonLat: [-77.4427, 38.91228], heading: 30, pitch: 90 }] });
    api.on('hoverfeature', (event: unknown) => setHovered(isHit(event)));
  }, []);

  return (
    <View style={styles.screen}>
      <IsardMapView ref={map} style={styles.map} options={OPTIONS} />
      <View style={styles.sheet}>
        <Text style={styles.title}>
          {hovered ? 'Orbiter OV-103, Discovery: 39 flights, 1984 to 2011' : 'The Space Shuttle Discovery'}
        </Text>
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
  title: { fontSize: 16, fontWeight: '600', color: '#1d2433' },
});

// The app's entry: in a React Native app, `index.js` registers it; on the web, React Native for Web runs it in the
// page's #root (an element, where React Native's types know only a native view's tag)
AppRegistry.registerComponent('Smithsonian', () => App);

const root = document.getElementById('root');

if (root) AppRegistry.runApplication('Smithsonian', { rootTag: root as unknown as RootTag, initialProps: {} });
