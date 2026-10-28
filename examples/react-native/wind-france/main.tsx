/**
 * Wind over France in a React Native app: the wind 10 m above the ground from Météo-France's AROME, its run of
 * 24 October 2026 at 15:00 UTC every 3 hours to 21:00, every 0.025° (about 2.5 km), cut to France from the model's
 * GRIB2 file and packed with CCSDS as Météo-France packs it, read in a worker (`readGrids`), as particles carried by it
 * (`addFlow`), their trails colored by its speed, through isard's API from the app (the view's `api`). Between two of
 * the model's hours, the field goes from one to the other (`setTime`). The model covers a box around France; out of
 * it (the bitmap's missing points), no particle is born.
 */
import { IsardMapView, type IsardMapViewHandle } from 'isard-react-native';
import { useEffect, useRef } from 'react';
import { AppRegistry, type RootTag, StyleSheet, View } from 'react-native';

const OPTIONS = { center: [2.4, 46.4], zoom: 5.4, basemap: 'osm-dark' };

/** The model's run: 24 October 2026 */
const DAY = Date.UTC(2026, 9, 24);
const HOUR = 3_600_000;
/** The model's file next to the TypeScript example, as an absolute URL: the map's page reads it from elsewhere */
const GRIB = new URL('../../wind-france/arome-wind-10m.grib2', location.href).href;

const App = () => {
  const map = useRef<IsardMapViewHandle>(null);

  // The wind drawn by isard's API, once: the calls wait in order for the map
  useEffect(() => {
    const view = map.current;

    if (!view) return;

    // Its 10 m wind's east and north components at 15:00, 18:00 and 21:00, paired by time (kept in the page)
    const fields = view.module('isard').windFields(view.api.readGrids(GRIB));

    view.api.addFlow({
      fields,
      time: new Date(DAY + 18 * HOUR),
      playing: true,
      // A finer model, a denser and slower field on screen than the world's
      density: 80,
      speed: 45,
    });
    // Another hour: the flow's `setTime(new Date(DAY + 20 * HOUR))`; `pause()`, `play()`
  }, []);

  return (
    <View style={styles.screen}>
      <IsardMapView ref={map} style={styles.map} options={OPTIONS} />
    </View>
  );
};

const styles = StyleSheet.create({
  screen: { flex: 1 },
  map: { flex: 1 },
});

// The app's entry: in a React Native app, `index.js` registers it; on the web, React Native for Web runs it in the
// page's #root (an element, where React Native's types know only a native view's tag)
AppRegistry.registerComponent('WindFrance', () => App);

const root = document.getElementById('root');

if (root) AppRegistry.runApplication('WindFrance', { rootTag: root as unknown as RootTag, initialProps: {} });
