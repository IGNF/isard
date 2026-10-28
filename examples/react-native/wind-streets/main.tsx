/**
 * Wind in the streets in a React Native app: the wind through the streets of Paris around the Louvre, as particles at
 * street level between the buildings of OpenFreeMap's Liberty style (`vectorTiles().streetWind`): the air goes round
 * the blocks and faster through the narrow streets (a potential flow round the buildings' footprints, computed in a
 * worker), through isard's API from the app (the view's `api`). The wind far away is NOAA's GFS model's at the map's
 * center (`windAt` over its GRIB2 file, read by `readGrids`) at noon UTC on 22 October 2026, told in a sheet of React
 * Native views; another hour turns the streets' flow at once (`setWind`).
 */
import { IsardMapView, type IsardMapViewHandle, ref } from 'isard-react-native';
import { useEffect, useRef, useState } from 'react';
import { AppRegistry, type RootTag, StyleSheet, Text, View } from 'react-native';

const CENTER = [2.3376, 48.8606];
const OPTIONS = { center: CENTER, zoom: 16.4, pitch: 55, bearing: 30, basemap: 'none' };

/** The model's run: 22 October 2026 at 00:00 UTC, its 10 m wind every 6 hours */
const RUN = Date.UTC(2026, 9, 22);
const HOUR = 3_600_000;
/** The model's file next to the wind example, as an absolute URL: the map's page reads it from elsewhere */
const GRIB = new URL('../../wind/gfs-wind-10m.grib2', location.href).href;
const POINTS = ['north', 'north-east', 'east', 'south-east', 'south', 'south-west', 'west', 'north-west'];

/** A wind's east and north components, m/s */
const isWind = (value: unknown): value is [u: number, v: number] =>
  Array.isArray(value) && value.length === 2 && value.every((c) => typeof c === 'number');

/** The wind in words: its speed and where it comes from */
const told = ([u, v]: [number, number]) => {
  const bearing = ((Math.atan2(-u, -v) * 180) / Math.PI + 360) % 360;

  return `${Math.hypot(u, v).toFixed(1)} m/s from the ${POINTS[Math.round(bearing / 45) % 8]}`;
};

const App = () => {
  const map = useRef<IsardMapViewHandle>(null);
  const [wind, setWind] = useState<string>();

  // The streets and their wind by isard's API, once: the calls wait in order for the map
  useEffect(() => {
    const view = map.current;

    if (!view) return;

    const tiles = view.api.vectorTiles({ style: ref('OPENFREEMAP_STYLES.liberty') });

    tiles.vectors();
    tiles.labels();

    const isard = view.module('isard');
    const fields = isard.windFields(view.api.readGrids(GRIB));
    const streets = tiles.streetWind({
      colors: [
        [0, '#1d4e89'],
        [2, '#2a9d8f'],
        [4, '#e9c46a'],
        [7, '#e76f51'],
        [10, '#9b2226'],
      ],
      width: 2.5,
      density: 90,
      speed: 120,
      playing: true,
    });

    /** The model's wind at the map's center at `hour` (UTC) for the streets, and in words */
    const setHour = async (hour: number) => {
      const at = isard.windAt(fields, new Date(RUN + hour * HOUR), CENTER);

      streets.setWind(at);

      const value = await view.valueOf(at);

      setWind(isWind(value) ? told(value) : undefined);
    };

    void setHour(12);
  }, []);

  return (
    <View style={styles.screen}>
      <IsardMapView ref={map} style={styles.map} options={OPTIONS} />
      <View style={styles.sheet}>
        <Text style={styles.title}>{wind ?? 'Reading the model…'}</Text>
        <Text style={styles.detail}>NOAA's GFS, 22 October 2026 at 12:00 UTC</Text>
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
  detail: { marginTop: 2, color: '#5b6475' },
});

// The app's entry: in a React Native app, `index.js` registers it; on the web, React Native for Web runs it in the
// page's #root (an element, where React Native's types know only a native view's tag)
AppRegistry.registerComponent('WindStreets', () => App);

const root = document.getElementById('root');

if (root) AppRegistry.runApplication('WindStreets', { rootTag: root as unknown as RootTag, initialProps: {} });
