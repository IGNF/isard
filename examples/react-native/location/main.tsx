/**
 * The phone's location on the map, in a React Native app: `expo-location` watches the device's position, drawn as a
 * dot within the circle of its accuracy (`<IsardMapView>` layers, their data set again as the position moves); a
 * button follows it (the view's ref easing the camera to each new position), a sheet of React Native views tells its
 * coordinates, accuracy and altitude. Without a position (refused, or none on this device), the IGN's head office
 * stands in for it. Here on the web through React Native for Web, the browser's geolocation answering.
 */
import * as Location from 'expo-location';
import { IsardMapView, type IsardMapViewHandle, type MapLayer } from 'isard-react-native';
import { useEffect, useMemo, useRef, useState } from 'react';
import { AppRegistry, Pressable, type RootTag, StyleSheet, Text, View } from 'react-native';

/** A position: where, how precisely (metres), how high (metres, if known) */
interface Fix {
  lonLat: [number, number];
  accuracy: number;
  altitude: number | undefined;
  simulated: boolean;
}

/** The IGN's head office in Saint-Mandé, for a device without a position */
const FALLBACK: Fix = { lonLat: [2.4246, 48.8457], accuracy: 35, altitude: undefined, simulated: true };

/** A circle of `radius` metres around a position, as a polygon of 64 sides */
const circle = ([lon, lat]: [number, number], radius: number): [number, number][] => {
  const dLat = radius / 111_320;
  const dLon = dLat / Math.cos((lat * Math.PI) / 180);

  return Array.from({ length: 65 }, (_, i) => {
    const a = (i / 64) * 2 * Math.PI;

    return [lon + dLon * Math.cos(a), lat + dLat * Math.sin(a)];
  });
};

/** The position's layers: the circle of its accuracy, the dot */
const layersOf = ({ lonLat, accuracy }: Fix): MapLayer[] => [
  {
    id: 'accuracy',
    type: 'fills',
    data: { type: 'Feature', properties: {}, geometry: { type: 'Polygon', coordinates: [circle(lonLat, accuracy)] } },
    color: '#2f6fd1',
    opacity: 0.18,
  },
  {
    id: 'me',
    type: 'circles',
    data: { type: 'Feature', properties: { name: 'You' }, geometry: { type: 'Point', coordinates: lonLat } },
    color: '#2f6fd1',
    radius: 8,
    strokeColor: '#ffffff',
    strokeWidth: 3,
  },
];

const App = () => {
  const map = useRef<IsardMapViewHandle>(null);
  const [fix, setFix] = useState<Fix>(FALLBACK);
  const [follow, setFollow] = useState(true);
  const layers = useMemo(() => layersOf(fix), [fix]);

  // The device's position, watched while the app shows (each one about every second or 5 metres)
  useEffect(() => {
    let subscription: Location.LocationSubscription | undefined;
    let gone = false;

    Location.requestForegroundPermissionsAsync().then(async ({ granted }) => {
      if (!granted || gone) return;
      subscription = await Location.watchPositionAsync(
        { accuracy: Location.Accuracy.High, timeInterval: 1000, distanceInterval: 5 },
        ({ coords }) =>
          setFix({
            lonLat: [coords.longitude, coords.latitude],
            accuracy: coords.accuracy ?? 50,
            altitude: coords.altitude ?? undefined,
            simulated: false,
          }),
      );
      if (gone) subscription.remove();
    });

    return () => {
      gone = true;
      subscription?.remove();
    };
  }, []);

  // Followed: the camera eased to each new position
  useEffect(() => {
    if (follow) map.current?.easeTo({ center: fix.lonLat }, 800).catch(() => undefined);
  }, [fix, follow]);

  return (
    <View style={styles.screen}>
      <IsardMapView
        ref={map}
        style={styles.map}
        options={{ center: FALLBACK.lonLat, zoom: 16.5, pitch: 45 }}
        layers={layers}
        // A move of the user's own stops the following
        onMoveEnd={({ center }) => {
          if (Math.hypot(center[0] - fix.lonLat[0], center[1] - fix.lonLat[1]) > 2e-4) setFollow(false);
        }}
      />
      <View style={styles.sheet}>
        <Text style={styles.title}>{fix.simulated ? 'No position: the IGN, Saint-Mandé' : 'You are here'}</Text>
        <Text style={styles.detail}>
          {fix.lonLat[1].toFixed(5)}°, {fix.lonLat[0].toFixed(5)}° · ± {Math.round(fix.accuracy)} m
          {fix.altitude === undefined ? '' : ` · ${Math.round(fix.altitude)} m high`}
        </Text>
        <Pressable style={[styles.button, follow && styles.on]} onPress={() => setFollow(!follow)}>
          <Text style={styles.label}>{follow ? 'Following you' : 'Follow me'}</Text>
        </Pressable>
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
  title: { fontSize: 17, fontWeight: '600', color: '#1d2433' },
  detail: { marginTop: 2, color: '#5b6475', fontVariant: ['tabular-nums'] },
  button: {
    alignSelf: 'flex-start',
    marginTop: 10,
    paddingVertical: 7,
    paddingHorizontal: 12,
    borderRadius: 8,
    backgroundColor: '#5b6475',
  },
  on: { backgroundColor: '#2f6fd1' },
  label: { color: '#ffffff', fontSize: 13, fontWeight: '600' },
});

// The app's entry: in a React Native app, `index.js` registers it; on the web, React Native for Web runs it in the
// page's #root (an element, where React Native's types know only a native view's tag)
AppRegistry.registerComponent('Location', () => App);

const root = document.getElementById('root');

if (root) AppRegistry.runApplication('Location', { rootTag: root as unknown as RootTag, initialProps: {} });
