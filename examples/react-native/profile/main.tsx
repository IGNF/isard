/**
 * Elevation profile in a React Native app: the relief along a line, from Chamonix (1,035 m) up to the Aiguille du Midi
 * (3,842 m), over the IGN's orthophotos and relief, through isard's API from the app (the view's `api`). The line lies
 * on the relief, its two ends are pins to drag; the relief is sampled along it (`elevationAt`, as fine as the relief
 * tiles loaded there: sampled again when finer ones arrive), its length, its lowest and highest points, what it climbs
 * and descends told in a sheet of React Native views, over the profile drawn as bars: a tap on one puts a dot on the
 * map at that point of the line, with its altitude.
 */
import type { LonLat } from 'isard';
import { IsardMapView, type IsardMapViewHandle, type MapLayer } from 'isard-react-native';
import { useEffect, useMemo, useRef, useState } from 'react';
import { AppRegistry, Pressable, type RootTag, StyleSheet, Text, View } from 'react-native';
import { END, lengthText, metres, type ProfilePoint, pointAt, START, summary } from '../../shared/profile.ts';

const OPTIONS = { preset: 'ign-ortho-3d', center: [6.88, 45.899], zoom: 12.9, pitch: 58, bearing: -160 };

/** Points sampled along the line, and bars of the profile in the sheet */
const SAMPLES = 240;
const BARS = 60;

/** A feature collection of one geometry, or none */
const collection = (geometry?: { type: string; coordinates: unknown }) => ({
  type: 'FeatureCollection',
  features: geometry ? [{ type: 'Feature', properties: {}, geometry }] : [],
});

/** The line between its ends, and the dot at the point of the profile shown */
const layersOf = ([a, b]: [LonLat, LonLat], shown: ProfilePoint | undefined): MapLayer[] => [
  {
    id: 'line',
    type: 'lines',
    data: collection({ type: 'LineString', coordinates: [a, b] }),
    color: '#ffcc33',
    width: 4,
  },
  {
    id: 'cursor',
    type: 'circles',
    data: collection(shown && { type: 'Point', coordinates: shown.lonLat }),
    color: '#ffcc33',
    radius: 7,
    strokeColor: '#1d2433',
    strokeWidth: 2,
  },
];

const isLonLat = (value: unknown): value is LonLat =>
  Array.isArray(value) && value.length === 2 && value.every((c) => typeof c === 'number');

/** Where a pin's drag event says it is */
const lonLatOf = (event: unknown): LonLat | undefined =>
  typeof event === 'object' && event !== null && 'lonLat' in event && isLonLat(event.lonLat) ? event.lonLat : undefined;

/** The line's length, its lowest and highest points, what it climbs and descends, in words */
const summaryText = (profile: readonly ProfilePoint[]) => {
  if (profile.length === 0) return 'Waiting for the relief…';

  const { length, lowest, highest, climb, descent } = summary(profile);

  return (
    `${lengthText(length)} · ${Math.round(lowest)} to ${Math.round(highest)} m · ` +
    `↗ ${Math.round(climb)} m · ↘ ${Math.round(descent)} m`
  );
};

const App = () => {
  const map = useRef<IsardMapViewHandle>(null);
  // The line's ends as the pins have them, the profile along it, the point of it shown
  const [ends, setEnds] = useState<[LonLat, LonLat]>([START, END]);
  const [profile, setProfile] = useState<ProfilePoint[]>([]);
  const [shown, setShown] = useState<ProfilePoint>();
  const layers = useMemo(() => layersOf(ends, shown), [ends, shown]);

  // The pins and the sampling by isard's API, once: the calls wait in order for the map
  useEffect(() => {
    const view = map.current;

    if (!view) return;

    // The ends where the sampling reads them, and its round: an older round's answers left out
    const line: [LonLat, LonLat] = [START, END];
    const sampling = { round: 0 };

    /** The relief sampled again along the line */
    const draw = async () => {
      const round = ++sampling.round;
      const [a, b] = line;
      const length = metres(a, b);
      const at = Array.from({ length: SAMPLES }, (_, i): LonLat => {
        const t = i / (SAMPLES - 1);

        return [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
      });
      const elevations = await Promise.all(at.map((lonLat) => view.valueOf(view.api.elevationAt(lonLat))));

      if (round !== sampling.round) return;
      setProfile(
        at.flatMap((lonLat, i) => {
          const elevation = elevations[i];

          return typeof elevation === 'number' ? [{ lonLat, distance: (length * i) / (SAMPLES - 1), elevation }] : [];
        }),
      );
    };

    /** An end dragged: the line follows it, the profile once it is dropped */
    const moved = (i: number, event: unknown, done: boolean) => {
      const lonLat = lonLatOf(event);

      if (!lonLat) return;
      line[i] = lonLat;
      setEnds([line[0], line[1]]);
      if (done) void draw();
    };

    // The ends: pins to drag, the line and the profile following them
    line.forEach((at, i) => {
      const pin = view.make('Marker', { draggable: true }).setLonLat(at).addTo(view.api);

      pin.on('drag', (event: unknown) => moved(i, event, false));
      pin.on('dragend', (event: unknown) => moved(i, event, true));
    });

    // Sampled again as finer relief loads (the map idles once it has)
    view.api.on('idle', () => void draw());
    void draw();
  }, []);

  /** The profile's bars: the altitude of the point nearest to each fraction of the line */
  const bars = useMemo(() => {
    const { lowest, highest } = summary(profile);
    const span = Math.max(highest - lowest, 1);

    return profile.length === 0
      ? []
      : Array.from({ length: BARS }, (_, i) => {
          const fraction = i / (BARS - 1);
          const p = pointAt(profile, fraction);

          return { fraction, height: p ? 4 + ((p.elevation - lowest) / span) * 56 : 0 };
        });
  }, [profile]);

  return (
    <View style={styles.screen}>
      <IsardMapView ref={map} style={styles.map} options={OPTIONS} layers={layers} />
      <View style={styles.sheet}>
        <Text style={styles.title}>{summaryText(profile)}</Text>
        <Text style={styles.detail}>
          {shown
            ? `${lengthText(shown.distance)} along: ${Math.round(shown.elevation)} m`
            : 'Drag the pins; tap the profile'}
        </Text>
        <View style={styles.chart}>
          {bars.map(({ fraction, height }) => (
            <Pressable key={fraction} style={styles.column} onPress={() => setShown(pointAt(profile, fraction))}>
              <View style={[styles.bar, { height }]} />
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
  title: { fontSize: 15, fontWeight: '600', color: '#1d2433', fontVariant: ['tabular-nums'] },
  detail: { marginTop: 2, color: '#5b6475', fontVariant: ['tabular-nums'] },
  chart: { flexDirection: 'row', alignItems: 'flex-end', height: 60, marginTop: 10 },
  column: { flex: 1, height: '100%', justifyContent: 'flex-end' },
  bar: { marginHorizontal: 0.5, borderTopLeftRadius: 2, borderTopRightRadius: 2, backgroundColor: '#c9a227' },
});

// The app's entry: in a React Native app, `index.js` registers it; on the web, React Native for Web runs it in the
// page's #root (an element, where React Native's types know only a native view's tag)
AppRegistry.registerComponent('Profile', () => App);

const root = document.getElementById('root');

if (root) AppRegistry.runApplication('Profile', { rootTag: root as unknown as RootTag, initialProps: {} });
