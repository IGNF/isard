/**
 * The globe in a React Native app: the IGN orthophotos (Géoplateforme; worldwide imagery at low zoom) on a sphere among
 * the stars, turning slowly until the map is touched (a function of the page run at each frame, through isard's API
 * from the app); a tap flies to the point (van Wijk and Nuij's path, as MapLibre's flyTo), the sphere blending into Web
 * Mercator on the way. The arrows go to the Moon and Mars: the body is set when a map is created, so each is a new
 * view (a new `key`), its mosaic added once it is there.
 */
import { IsardMapView, type IsardMapViewHandle, js } from 'isard-react-native';
import { useRef, useState } from 'react';
import { Pressable, StyleSheet, Text, View } from 'react-native';
import { BODIES, cameraOf, EARTH, flightZoom } from '../../shared/globe.ts';
import { mount } from '../shared/mount.ts';

const App = () => {
  const map = useRef<IsardMapViewHandle>(null);
  const [index, setIndex] = useState(0);
  const shown = BODIES[index] ?? EARTH;
  const { body, name, text, mosaic } = shown;
  const options = {
    body,
    ...cameraOf(shown),
    projection: 'globe',
    ...(body === 'earth' ? { basemap: 'ign-ortho' } : {}),
  };
  const step = (by: number) => setIndex((i) => (i + by + BODIES.length) % BODIES.length);

  // Once the map is there: the body's mosaic, then a few degrees a second, a step of the map's frames (a gesture stops
  // it: it stops the map's animation)
  const ready = ({ api }: IsardMapViewHandle) => {
    if (mosaic) api.addRaster({ ...mosaic, grid: 'equirectangular' });
    api.animate(
      js(`(() => {
        let last;
        return (now) => {
          const { center } = map.getCamera();
          map.setCamera({ center: [center[0] + ((now - (last ?? now)) / 1000) * 4, center[1]] });
          last = now;
          return true;
        };
      })()`),
    );
  };

  return (
    <View style={styles.screen}>
      <IsardMapView
        key={name}
        ref={map}
        style={styles.map}
        options={options}
        onReady={ready}
        // A tap: a flight there, down to the city (or the crater)
        onClick={({ lonLat }) => {
          if (lonLat)
            map.current?.flyTo({ center: lonLat, zoom: flightZoom(shown), pitch: 45 }, 5000).catch(() => undefined);
        }}
      />
      <Pressable style={[styles.arrow, styles.previous]} accessibilityLabel="Previous body" onPress={() => step(-1)}>
        <Text style={styles.arrowText}>‹</Text>
      </Pressable>
      <Pressable style={[styles.arrow, styles.next]} accessibilityLabel="Next body" onPress={() => step(1)}>
        <Text style={styles.arrowText}>›</Text>
      </Pressable>
      <View style={styles.sheet}>
        <Text style={styles.title}>{name}</Text>
        <Text style={styles.text}>{text}</Text>
      </View>
    </View>
  );
};

const styles = StyleSheet.create({
  screen: { flex: 1, backgroundColor: '#000' },
  map: { flex: 1 },
  arrow: {
    position: 'absolute',
    top: '50%',
    width: 44,
    height: 44,
    marginTop: -22,
    alignItems: 'center',
    justifyContent: 'center',
    borderRadius: 22,
    borderWidth: 1,
    borderColor: 'rgba(255, 255, 255, 0.35)',
    backgroundColor: 'rgba(0, 0, 0, 0.35)',
  },
  previous: { left: 12 },
  next: { right: 12 },
  arrowText: { color: '#fff', fontSize: 26, lineHeight: 28 },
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
  text: { marginTop: 4, fontSize: 13, color: '#5b6475' },
});

mount('Globe', App);
