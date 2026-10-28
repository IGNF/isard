/**
 * Bâtiments 3D in a React Native app: the IGN's buildings of France in 3D (3D Tiles 1.1: their roofs from the BD TOPO
 * and the LiDAR HD, a beta) over OpenFreeMap's Liberty style, its ground as images draped over the IGN relief
 * (`raster`: the light way), in place of its raised buildings where they have some (`vectors({ layers: its buildings,
 * buildings3d })`: the style's kept elsewhere); its trees, street lamps, furniture and labels, hidden behind the
 * buildings, through isard's API from the app (the view's `api`). The buildings' heights are altitudes, hence the
 * relief. The streets stay geometry, to glow at night. A building tapped gives its BD TOPO attributes (`pickFeature`)
 * in a sheet of React Native views. The camera tilts up to the horizon (`maxPitch: 85`).
 */
import { IsardMapView, type IsardMapViewHandle, type IsardObject, js, ref } from 'isard-react-native';
import { useEffect, useRef, useState } from 'react';
import { AppRegistry, type RootTag, StyleSheet, Text, View } from 'react-native';

const OPTIONS = {
  center: [2.3322, 48.8705],
  zoom: 16.8,
  pitch: 62,
  // Tilted up to the horizon, the sky over the city
  maxPitch: 85,
  bearing: -20,
  basemap: 'none',
  // The ground at its altitude (the IGN's RGE ALTI): the buildings' heights are altitudes
  terrain: { model: 'ign' },
  // Less drawn on a device that cannot keep up: fewer pixels, then no shadows, coarser buildings far away
  quality: 'auto',
  // A summer noon at the Opéra (a blue sky, a white light); the night, the streets glowing and the windows lit:
  // api.setSun({ date: new Date('2026-06-21T21:30:00Z') })
  sun: { date: new Date('2026-06-21T10:30:00Z') },
};

/** The attributes shown, by their BD TOPO name: what a building is used for, its height, storeys, dwellings, age */
const SHOWN: Record<string, string> = {
  usage_1: 'Use',
  usage_2: 'Also',
  nature: 'Kind',
  hauteur: 'Height (m)',
  nombre_d_etages: 'Storeys',
  nombre_de_logements: 'Dwellings',
  date_d_apparition: 'Built',
  identifiants_rnb: 'RNB',
  cleabs: 'BD TOPO',
};

const isPicked = (value: unknown): value is { feature: { properties: Record<string, unknown> } } =>
  typeof value === 'object' &&
  value !== null &&
  'feature' in value &&
  typeof value.feature === 'object' &&
  value.feature !== null &&
  'properties' in value.feature &&
  typeof value.feature.properties === 'object' &&
  value.feature.properties !== null;

/** A building of Bâtiments 3D picked: its attributes */
const describe = (properties: Record<string, unknown>): string[] =>
  Object.entries(SHOWN).flatMap(([name, label]) => {
    const value = properties[name];

    if (value === undefined || value === null || value === '') return [];

    return [`${label}: ${name === 'date_d_apparition' ? String(value).slice(0, 4) : String(value)}`];
  });

const App = () => {
  const map = useRef<IsardMapViewHandle>(null);
  const buildings = useRef<IsardObject>(undefined);
  const [picked, setPicked] = useState<string[]>([]);

  // The city drawn by isard's API, once: the calls wait in order for the map
  useEffect(() => {
    const view = map.current;

    if (!view) return;

    const tiles = view.api.vectorTiles({ style: ref('OPENFREEMAP_STYLES.liberty') });

    // The ground, the streets, the water as images draped over the relief: the light way under 3D buildings (as
    // geometry on the relief, they cost some three times as much a frame)
    tiles.raster({ layers: js("(l) => l.type !== 'fill-extrusion'") });

    // The streets as geometry (they glow at night), the buildings of Bâtiments 3D where it has some, a neutral grey,
    // the style's raised elsewhere
    const city = tiles.vectors({
      layers: js("(l) => l.type === 'fill-extrusion' || isard.isStreet(l)"),
      buildings3d: view.module('isard/geoplateforme').batiments3d({ color: '#d0d0d0' }),
    });

    tiles.trees({ colors: { crown: [0.2, 0.42, 0.12, 1] } });
    tiles.lamps();
    tiles.furniture();
    // The streets, places and stations named, not the shops (OpenFreeMap Liberty's `poi_r1`, `poi_r7`, `poi_r20`)
    tiles.labels({ layers: js('(l) => !/^poi_r\\d+$/.test(l.id)') });
    buildings.current = view.get(city, 'buildings3d');
  }, []);

  return (
    <View style={styles.screen}>
      <IsardMapView
        ref={map}
        style={styles.map}
        options={OPTIONS}
        // The building under a tap: its attributes
        onClick={async ({ point }) => {
          const view = map.current;

          if (!view || !buildings.current) return;

          const hit = await view.valueOf(view.api.pickFeature(point, { layers: [buildings.current] }));

          setPicked(isPicked(hit) ? describe(hit.feature.properties) : []);
        }}
      />
      <View style={styles.sheet}>
        {picked.length > 0 ? (
          picked.map((line) => (
            <Text key={line} style={styles.line}>
              {line}
            </Text>
          ))
        ) : (
          <Text style={styles.title}>Tap a building</Text>
        )}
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
  line: { color: '#1d2433' },
});

// The app's entry: in a React Native app, `index.js` registers it; on the web, React Native for Web runs it in the
// page's #root (an element, where React Native's types know only a native view's tag)
AppRegistry.registerComponent('Batiments3d', () => App);

const root = document.getElementById('root');

if (root) AppRegistry.runApplication('Batiments3d', { rootTag: root as unknown as RootTag, initialProps: {} });
