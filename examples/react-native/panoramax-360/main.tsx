/**
 * Panoramax 360° in a React Native app: a walk in the 360° photos of Panoramax along the Louvre (a survey car's
 * sequence of the IGN's instance), each projected onto OpenFreeMap's city around (`addPanoramas({ photos })` of
 * `panoramaxPanoramas`), through isard's API from the app (the view's `api` and `module`). The sequence read around its
 * first photo (`panoramaxSequence(…, { around })`: a day's drive, thousands of photos), the eye in its place: the drag
 * looks around, the wheel, Z and S go to the next photos; where the walk starts in a sheet of React Native views.
 */
import { IsardMapView, type IsardMapViewHandle, ref } from 'isard-react-native';
import { useEffect, useRef, useState } from 'react';
import { AppRegistry, type RootTag, StyleSheet, Text, View } from 'react-native';

/** A survey car's 360° photos of 8 May 2025, and the one the walk starts at: rue de Rivoli, by the Louvre */
const SEQUENCE = '9fe7f3ab-14e3-4174-8731-b06e31d9577b';
const START = 'b0b8a672-d1a8-4625-9ae3-7a104bb98b2d';

const OPTIONS = { center: [2.3337, 48.8609], zoom: 18, pitch: 60, basemap: 'none' };

/** A Panoramax photo, as `panoramaxSequence` gives them: what the app reads of it */
interface Picture {
  id: string;
  projection: string;
  date: string;
  producer: string;
  license: string;
}

const isPicture = (value: unknown): value is Picture =>
  typeof value === 'object' &&
  value !== null &&
  'id' in value &&
  typeof value.id === 'string' &&
  'projection' in value &&
  typeof value.projection === 'string' &&
  'date' in value &&
  typeof value.date === 'string' &&
  'producer' in value &&
  typeof value.producer === 'string' &&
  'license' in value &&
  typeof value.license === 'string';

const App = () => {
  const map = useRef<IsardMapViewHandle>(null);
  const [caption, setCaption] = useState('Reading the sequence…');

  // The city and the walk made by isard's API, once: the calls wait in order for the map
  useEffect(() => {
    const view = map.current;

    if (!view) return;

    const city = view.api.vectorTiles({ style: ref('OPENFREEMAP_STYLES.liberty') });

    // The buildings the photos are projected onto, solid; the trees and the labels
    city.vectors({ roofs: 'generated' }).setPaintProperty('building-3d', 'fill-extrusion-opacity', 1);
    city.trees({ colors: { crown: [0.2, 0.42, 0.12, 1] } });
    city.labels();

    const isard = view.module('isard');
    // Some 300 photos before the first and as many after it, as panoramas
    const pictures = isard.panoramaxSequence(SEQUENCE, { around: START, max: 600 });
    const panoramas = view.api.addPanoramas({ photos: isard.panoramaxPanoramas(pictures), backgroundDistance: 300 });

    // In the street at the first photo, once the sequence is read (the panoramas made by then)
    view.valueOf(pictures).then(
      (list) => {
        const spheres = (Array.isArray(list) ? list : [])
          .filter(isPicture)
          .filter((p) => p.projection === 'equirectangular');
        const index = Math.max(
          0,
          spheres.findIndex((p) => p.id === START),
        );
        const picture = spheres[index];

        panoramas.enter({ index });
        if (picture) {
          setCaption(
            `${index + 1} of ${spheres.length} · ${picture.date.slice(0, 10)} · ${picture.producer} · ${picture.license}`,
          );
        }
      },
      () => undefined,
    );
    // Above the street, the photo still projected onto it: panoramas.exit(), then panoramas.show(index)
  }, []);

  return (
    <View style={styles.screen}>
      <IsardMapView ref={map} style={styles.map} options={OPTIONS} />
      <View style={styles.sheet}>
        <Text style={styles.title}>{caption}</Text>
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
AppRegistry.registerComponent('Panoramax360', () => App);

const root = document.getElementById('root');

if (root) AppRegistry.runApplication('Panoramax360', { rootTag: root as unknown as RootTag, initialProps: {} });
